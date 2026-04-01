use once_cell::sync::Lazy;
use oximd_core::StructuredLineRecord;
use regex::Regex;

static SENTENCE_END_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"[.!?]+$").unwrap());
static STRUCT_LIST_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^(?:[-*+•○◦·]\s+|\d+[\.\)]\s+|[A-Za-z][\.\)]\s+)").unwrap());
static STRUCT_ISBN_RE: Lazy<Regex> = Lazy::new(|| {
    Regex::new(r"(?i)\bisbn(?:-1[03])?:?\s*(?:97[89][\s-]?)?[\dXx][\dXx\s-]*").unwrap()
});
static STRUCT_URLISH_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)(?:https?://|www\.|[\w.+-]+@[\w.-]+\.\w+)").unwrap());
static STRUCT_PRICE_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)(?:US|CAN|EUR|GBP|R\$)?\s*[$€£]\s*\d").unwrap());
static URL_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)(https?://[^\s<>]+|www\.[^\s<>]+)").unwrap());
static FOOTER_DASH_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"^[-–—]\s*[-–—]?\s*\d*\s*$").unwrap());
static FOOTER_PAGENUM_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^\d+\s*$").unwrap());
static FOOTER_PAGE_LABEL_RE: Lazy<Regex> =
    Lazy::new(|| Regex::new(r"(?i)^Page\s+\d+\s*$").unwrap());
static FINALIZE_FOOTER_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^-+\s*-+\s*\d*$").unwrap());
static MARKDOWN_LIST_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^(?:[-*+]\s+|\d+\.\s+)").unwrap());
static HYHENATION_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"([a-z])-\n\s*([a-z])").unwrap());
static SPACE_BEFORE_PUNCT_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"\s+([,.;:?!])").unwrap());
static BULLET_PREFIX_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[•○◦·\-–—]\s+").unwrap());
static NUMBERED_PREFIX_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^(\d+)[\.\)]\s+").unwrap());
static ALPHA_PREFIX_RE: Lazy<Regex> = Lazy::new(|| Regex::new(r"^[a-z][\.\)]\s+").unwrap());

pub fn render_markdown_table(grid: &[Vec<String>]) -> Vec<String> {
    if grid.is_empty() {
        return Vec::new();
    }
    let n_cols = grid.iter().map(|row| row.len()).max().unwrap_or(0);
    if n_cols == 0 {
        return Vec::new();
    }

    let alignments = {
        let inferred = infer_column_alignments(grid);
        if inferred.len() == n_cols {
            inferred
        } else {
            vec!["left"; n_cols]
        }
    };
    let mut separator_line = String::new();
    separator_line.push('|');
    for align in &alignments {
        separator_line.push(' ');
        separator_line.push_str(match *align {
            "right" => "---:",
            "center" => ":---:",
            _ => ":---",
        });
        separator_line.push(' ');
        separator_line.push('|');
    }

    let mut lines = Vec::with_capacity(grid.len() + 2);
    lines.push(render_markdown_table_row(grid.first().unwrap(), n_cols));
    lines.push(separator_line);
    for row in grid.iter().skip(1) {
        lines.push(render_markdown_table_row(row, n_cols));
    }
    lines.push(String::new());
    lines
}

pub fn render_structured_payload_markdown(
    kind: &str,
    heading_level: Option<usize>,
    heading_line_count: usize,
    lines: &[StructuredLineRecord],
    table_grid: Option<&Vec<Vec<String>>>,
) -> Vec<String> {
    if let Some(grid) = table_grid {
        return render_markdown_table(grid.as_slice());
    }

    if lines.len() == 1 && is_plain_line_record(&lines[0]) {
        let line_text = lines[0].text.as_str();
        if kind == "heading" {
            let level = heading_level.unwrap_or(2);
            let heading_text = normalize_heading_markdown(line_text);
            if heading_text.is_empty() {
                return Vec::new();
            }
            return vec![
                format!("{} {}", "#".repeat(level), heading_text),
                String::new(),
            ];
        }

        let para = normalize_simple_rendered_line_text(line_text, kind);
        if para.is_empty() {
            return Vec::new();
        }
        return vec![para, String::new()];
    }

    let rendered_lines: Vec<String> = lines
        .iter()
        .map(render_structured_line_record)
        .filter(|line| !line.trim().is_empty())
        .collect();
    if rendered_lines.is_empty() {
        return Vec::new();
    }

    if kind != "heading"
        && lines
            .iter()
            .any(|line| line.math_kind.as_deref() == Some("display"))
    {
        return render_mixed_math_block(lines);
    }

    if kind == "heading" {
        let level = heading_level.unwrap_or(2);
        let heading_line = format!(
            "{} {}",
            "#".repeat(level),
            heading_text_from_structured_line_records(lines, heading_line_count)
        );
        let split_at = if heading_line_count > 0 {
            heading_line_count.min(rendered_lines.len())
        } else {
            rendered_lines.len()
        };

        if split_at >= rendered_lines.len() {
            return vec![heading_line, String::new()];
        }

        let tail_lines: Vec<String> = rendered_lines.into_iter().skip(split_at).collect();
        let para = normalize_rendered_lines_text(&tail_lines, "paragraph");
        let mut out = vec![heading_line, String::new()];
        if !para.trim().is_empty() {
            out.push(para);
            out.push(String::new());
        }
        return out;
    }

    let para = normalize_rendered_lines_text(&rendered_lines, kind);
    vec![para, String::new()]
}

fn render_mixed_math_block(lines: &[StructuredLineRecord]) -> Vec<String> {
    let mut out = Vec::new();
    let mut paragraph_buffer = Vec::new();

    for line in lines {
        let rendered = render_structured_line_record(line);
        if rendered.trim().is_empty() {
            continue;
        }
        if line.math_kind.as_deref() == Some("display") {
            if !paragraph_buffer.is_empty() {
                let para = normalize_rendered_lines_text(&paragraph_buffer, "paragraph");
                if !para.trim().is_empty() {
                    out.push(para);
                    out.push(String::new());
                }
                paragraph_buffer.clear();
            }
            out.push(rendered);
            out.push(String::new());
        } else {
            paragraph_buffer.push(rendered);
        }
    }

    if !paragraph_buffer.is_empty() {
        let para = normalize_rendered_lines_text(&paragraph_buffer, "paragraph");
        if !para.trim().is_empty() {
            out.push(para);
            out.push(String::new());
        }
    }

    out
}

pub fn finalize_markdown_output(
    markdown: &str,
    defragment_short: bool,
    orphan_max_len: usize,
) -> String {
    let mut text = collapse_markdown_blank_runs(markdown);
    if defragment_short {
        text = defragment_orphans_text(&text, orphan_max_len);
    }
    let filtered = text
        .lines()
        .filter(|line| !FINALIZE_FOOTER_RE.is_match(line.trim()))
        .collect::<Vec<_>>()
        .join("\n");
    let collapsed = SPACE_BEFORE_PUNCT_RE
        .replace_all(&filtered, "$1")
        .to_string();
    collapsed.trim().to_string()
}

pub fn is_footer_noise(text: &str) -> bool {
    let s = text.trim();
    !s.is_empty()
        && (FOOTER_DASH_RE.is_match(s)
            || FOOTER_PAGENUM_RE.is_match(s)
            || FOOTER_PAGE_LABEL_RE.is_match(s))
}

pub fn estimate_table_row_capacity(row: &[String], n_cols: usize) -> usize {
    let cell_bytes = row
        .iter()
        .take(n_cols)
        .map(|cell| cell.len().saturating_mul(2) + 2)
        .sum::<usize>();
    1 + n_cols.saturating_mul(3) + cell_bytes
}

fn infer_column_alignments(grid: &[Vec<String>]) -> Vec<&'static str> {
    if grid.len() < 2 {
        return Vec::new();
    }
    let n_cols = grid.first().map(|row| row.len()).unwrap_or(0);
    let mut alignments = Vec::with_capacity(n_cols);
    for col_idx in 0..n_cols {
        let mut numeric_count = 0usize;
        let mut total_count = 0usize;
        for row in grid.iter().skip(1) {
            let Some(cell) = row.get(col_idx) else {
                continue;
            };
            let cell = cell.trim();
            if cell.is_empty() {
                continue;
            }
            total_count += 1;
            if cell_looks_numeric_for_alignment(cell) {
                numeric_count += 1;
            }
        }
        if total_count > 0 && (numeric_count as f64 / total_count as f64) > 0.7 {
            alignments.push("right");
        } else {
            alignments.push("left");
        }
    }
    alignments
}

fn cell_looks_numeric_for_alignment(cell: &str) -> bool {
    let trimmed = cell.trim();
    if trimmed.is_empty() {
        return false;
    }

    let mut clean = String::with_capacity(trimmed.len());
    let mut saw_content = false;
    let mut skipped_sign = false;
    for ch in trimmed.chars() {
        match ch {
            ',' | '$' | '%' | '(' | ')' => {}
            '+' | '-' if !saw_content && !skipped_sign => {
                skipped_sign = true;
            }
            ch if ch.is_whitespace() && !saw_content => {}
            _ => {
                clean.push(ch);
                saw_content = true;
            }
        }
    }

    clean.trim().parse::<f64>().is_ok()
}

fn push_normalized_escaped_markdown(out: &mut String, text: &str) {
    let raw = text.trim();
    if matches!(raw, "|" | "||" | "¦") {
        return;
    }
    if raw.is_ascii()
        && !raw.bytes().any(|byte| {
            matches!(
                byte,
                b'\\' | b'`' | b'*' | b'_' | b'{' | b'[' | b'}' | b']' | b'<' | b'>' | b'|'
            )
        })
    {
        out.push_str(raw);
        return;
    }
    for ch in raw.chars() {
        match ch {
            '\u{2018}' | '\u{2019}' => out.push('\''),
            '\u{201c}' | '\u{201d}' => out.push('"'),
            '\u{2013}' | '\u{2014}' => out.push('-'),
            '\u{2026}' => out.push_str("..."),
            '\\' | '`' | '*' | '_' | '{' | '[' | '}' | ']' | '<' | '>' | '|' => {
                out.push('\\');
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
}

fn render_markdown_table_row(row: &[String], n_cols: usize) -> String {
    let mut out = String::new();
    out.push('|');
    for col_idx in 0..n_cols {
        out.push(' ');
        if let Some(cell) = row.get(col_idx) {
            push_normalized_escaped_markdown(&mut out, cell);
        }
        out.push(' ');
        out.push('|');
    }
    out
}

fn escape_markdown_text(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        if "\\`*_{[]}<>|".contains(ch) {
            out.push('\\');
        }
        out.push(ch);
    }
    out
}

fn normalize_punctuation_text(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        match ch {
            '\u{2018}' | '\u{2019}' => out.push('\''),
            '\u{201c}' | '\u{201d}' => out.push('"'),
            '\u{2013}' | '\u{2014}' => out.push('-'),
            '\u{2026}' => out.push_str("..."),
            _ => out.push(ch),
        }
    }
    out
}

fn linkify_urls_text(text: &str) -> String {
    URL_RE
        .replace_all(text, |caps: &regex::Captures| {
            let url = caps.get(0).map(|m| m.as_str()).unwrap_or_default();
            if url.starts_with('<') && url.ends_with('>') {
                url.to_string()
            } else if url.to_lowercase().starts_with("www.") {
                format!("<https://{}>", url)
            } else {
                format!("<{}>", url)
            }
        })
        .to_string()
}

fn wrap_inline_text(text: &str, bold: bool, italic: bool) -> String {
    if text.is_empty() {
        return String::new();
    }
    if bold && italic {
        format!("***{}***", text)
    } else if bold {
        format!("**{}**", text)
    } else if italic {
        format!("*{}*", text)
    } else {
        text.to_string()
    }
}

fn safe_join_texts(parts: &[String]) -> String {
    if parts.is_empty() {
        return String::new();
    }
    let mut out = String::new();
    for (idx, part) in parts.iter().enumerate() {
        if part.is_empty() {
            continue;
        }
        if idx == 0 {
            out.push_str(part);
        } else if out.ends_with(' ') || part.starts_with(' ') {
            out.push_str(part);
        } else {
            out.push(' ');
            out.push_str(part);
        }
    }
    out
}

fn fix_hyphenation_text(text: &str) -> String {
    HYHENATION_RE.replace_all(text, "$1$2").to_string()
}

fn is_list_line_text(text: &str) -> bool {
    MARKDOWN_LIST_RE.is_match(text.trim())
}

fn normalize_list_line_text(line: &str) -> String {
    let s = line.trim_start();
    if BULLET_PREFIX_RE.is_match(s) {
        return BULLET_PREFIX_RE.replace(s, "- ").to_string();
    }
    if let Some(caps) = NUMBERED_PREFIX_RE.captures(s) {
        let num = caps.get(1).map(|m| m.as_str()).unwrap_or("1");
        return NUMBERED_PREFIX_RE
            .replace(s, format!("{}. ", num))
            .to_string();
    }
    if ALPHA_PREFIX_RE.is_match(s) {
        return ALPHA_PREFIX_RE.replace(s, "- ").to_string();
    }
    line.trim().to_string()
}

fn strip_markdown_probe_chars(text: &str) -> String {
    text.chars()
        .filter(|ch| !matches!(ch, '*' | '_' | '`' | '\\' | '[' | ']'))
        .collect()
}

fn collapse_markdown_blank_runs(text: &str) -> String {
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

fn defragment_orphans_text(text: &str, max_len: usize) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut i = 0usize;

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
        {
            let mut j = out.len();
            while j > 0 && out[j - 1].trim().is_empty() {
                j -= 1;
            }
            if j > 0 {
                let prev = out[j - 1].trim();
                let current = trimmed;
                let probe = strip_markdown_probe_chars(current);
                if !(prev.starts_with('#')
                    || is_list_line_text(prev)
                    || prev.starts_with('|')
                    || STRUCT_ISBN_RE.is_match(prev)
                    || STRUCT_ISBN_RE.is_match(current)
                    || STRUCT_URLISH_RE.is_match(prev)
                    || STRUCT_URLISH_RE.is_match(current)
                    || STRUCT_PRICE_RE.is_match(prev)
                    || STRUCT_PRICE_RE.is_match(current)
                    || matches!(
                        current.chars().next(),
                        Some('"') | Some('\'') | Some('“') | Some('‘')
                    )
                    || looks_headingish_line(probe.as_str()))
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

fn unwrap_hard_breaks_text(lines: &[String]) -> String {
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
            out.push(trimmed.to_string());
            continue;
        }

        if line.ends_with("  ") {
            buf.push(line.trim_end().to_string());
            flush(&mut out, &mut buf);
            continue;
        }

        buf.push(trimmed.to_string());

        if SENTENCE_END_RE.is_match(trimmed) {
            if let Some(next_line) = lines.get(i + 1).map(|line| line.trim()) {
                if !next_line.is_empty()
                    && next_line
                        .chars()
                        .next()
                        .map(|ch| !ch.is_uppercase())
                        .unwrap_or(false)
                {
                    continue;
                }
            }
            flush(&mut out, &mut buf);
        }
    }

    flush(&mut out, &mut buf);
    out.join("\n")
}

fn normalize_rendered_lines_text(rendered_lines: &[String], kind: &str) -> String {
    let para_text = fix_hyphenation_text(&rendered_lines.join("\n"));
    let mut lines: Vec<String> = Vec::new();

    for line in para_text.lines() {
        if line.trim().is_empty() {
            lines.push(String::new());
            continue;
        }
        if is_footer_noise(line) {
            continue;
        }
        if kind == "list" {
            lines.push(normalize_list_line_text(line));
        } else {
            lines.push(line.trim().to_string());
        }
    }

    let para = unwrap_hard_breaks_text(&lines);
    let para = normalize_punctuation_text(&para);
    linkify_urls_text(&para)
}

fn normalize_heading_markdown(text: &str) -> String {
    let escaped = escape_markdown_text(text);
    let collapsed = normalize_spaces(&escaped);
    let trimmed = collapsed
        .trim_matches(|ch| matches!(ch, ' ' | '-' | ':' | '–' | '—'))
        .to_string();
    normalize_punctuation_text(&trimmed)
}

fn render_structured_line_record(line: &StructuredLineRecord) -> String {
    if let Some(kind) = line.math_kind.as_deref() {
        let tex = line
            .math_tex
            .as_deref()
            .filter(|text| !text.trim().is_empty())
            .unwrap_or_default()
            .trim()
            .to_string();
        if kind == "display" {
            if tex.starts_with("$$") && tex.ends_with("$$") {
                return tex;
            }
            return format!("$$\n{}\n$$", tex);
        }
        return tex;
    }

    let mut parts: Vec<String> = Vec::new();
    for span in &line.spans {
        let escaped = escape_markdown_text(&span.text);
        parts.push(wrap_inline_text(&escaped, span.bold, span.italic));
    }
    safe_join_texts(&parts)
}

fn is_plain_line_record(line: &StructuredLineRecord) -> bool {
    if line.math_kind.is_some() || line.math_tex.is_some() || line.spans.len() != 1 {
        return false;
    }
    let span = &line.spans[0];
    !span.bold && !span.italic && line.text.trim() == span.text.trim()
}

fn normalize_simple_rendered_line_text(text: &str, kind: &str) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() || is_footer_noise(trimmed) {
        return String::new();
    }
    if kind == "list" {
        return normalize_list_line_text(trimmed);
    }
    let para = normalize_punctuation_text(trimmed);
    linkify_urls_text(&para)
}

fn heading_text_from_structured_line_records(
    lines: &[StructuredLineRecord],
    heading_line_count: usize,
) -> String {
    let count = if heading_line_count > 0 {
        heading_line_count.min(lines.len())
    } else {
        lines.len()
    };
    let line_texts: Vec<String> = lines
        .iter()
        .take(count)
        .map(|line| line.text.clone())
        .collect();
    let raw = line_texts
        .iter()
        .map(|line_text| line_text.as_str())
        .filter(|line| !line.trim().is_empty())
        .collect::<Vec<&str>>()
        .join(" ");
    normalize_heading_markdown(&raw)
}

fn normalize_spaces(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return String::new();
    }

    let mut normalized = String::with_capacity(trimmed.len());
    push_normalized_fragment(&mut normalized, trimmed);
    normalized
}

fn normalize_joined_parts(parts: &[String]) -> String {
    let mut normalized = String::new();
    for part in parts {
        if part.trim().is_empty() {
            continue;
        }
        if !normalized.is_empty() {
            normalized.push(' ');
        }
        push_normalized_fragment(&mut normalized, part);
    }
    normalized
}

fn push_normalized_fragment(out: &mut String, text: &str) {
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

fn looks_numbered_heading(text: &str) -> bool {
    let text = normalize_spaces(text);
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

fn looks_headingish_line(text: &str) -> bool {
    let text = normalize_spaces(text);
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
    if STRUCT_LIST_RE.is_match(&text) || text.contains('|') {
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

#[cfg(test)]
mod tests {
    use super::*;
    use oximd_core::StructuredSpanRecord;

    #[test]
    fn table_render_has_separator() {
        let grid = vec![
            vec!["A".to_string(), "B".to_string()],
            vec!["1".to_string(), "2".to_string()],
        ];
        let lines = render_markdown_table(&grid);
        assert_eq!(lines[0], "| A | B |");
        assert!(lines[1].contains("---"));
    }

    #[test]
    fn table_render_right_aligns_numeric_cells_with_punctuation() {
        let grid = vec![
            vec!["Label".to_string(), "Value".to_string()],
            vec!["North".to_string(), "$1,234.50".to_string()],
            vec!["South".to_string(), "(5.0%)".to_string()],
            vec!["West".to_string(), "- 42".to_string()],
        ];

        let lines = render_markdown_table(&grid);
        assert_eq!(lines[1], "| :--- | ---: |");
    }

    #[test]
    fn finalize_markdown_collapses_footer_noise() {
        let markdown = "Hello\n\n--- -- 1\n";
        assert_eq!(finalize_markdown_output(markdown, false, 40), "Hello");
    }

    #[test]
    fn render_structured_payload_formats_heading() {
        let lines = vec![StructuredLineRecord {
            text: "Introduction".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "Introduction".to_string(),
                size: 14.0,
                bold: true,
                italic: false,
            }],
            math_kind: None,
            math_tex: None,
        }];
        let rendered = render_structured_payload_markdown("heading", Some(2), 1, &lines, None);
        assert_eq!(rendered[0], "## Introduction");
    }

    #[test]
    fn render_structured_payload_keeps_display_math_on_separate_blocks() {
        let lines = vec![
            StructuredLineRecord {
                text: "Before math".to_string(),
                spans: vec![StructuredSpanRecord {
                    text: "Before math".to_string(),
                    size: 10.0,
                    bold: false,
                    italic: false,
                }],
                math_kind: None,
                math_tex: None,
            },
            StructuredLineRecord {
                text: "$$\\int_0^1 x^2 dx = 1/3$$".to_string(),
                spans: vec![StructuredSpanRecord {
                    text: "$$\\int_0^1 x^2 dx = 1/3$$".to_string(),
                    size: 10.0,
                    bold: false,
                    italic: false,
                }],
                math_kind: Some("display".to_string()),
                math_tex: Some("$$\\int_0^1 x^2 dx = 1/3$$".to_string()),
            },
            StructuredLineRecord {
                text: "After math".to_string(),
                spans: vec![StructuredSpanRecord {
                    text: "After math".to_string(),
                    size: 10.0,
                    bold: false,
                    italic: false,
                }],
                math_kind: None,
                math_tex: None,
            },
        ];

        let rendered = render_structured_payload_markdown("paragraph", None, 0, &lines, None);
        assert_eq!(rendered[0], "Before math");
        assert_eq!(rendered[2], "$$\\int_0^1 x^2 dx = 1/3$$");
        assert_eq!(rendered[4], "After math");
    }

    #[test]
    fn render_paragraph_preserves_hierarchical_markers() {
        let lines = vec![
            StructuredLineRecord {
                text: "i) Individual shareholders holding".to_string(),
                spans: vec![StructuredSpanRecord {
                    text: "i) Individual shareholders holding".to_string(),
                    size: 10.0,
                    bold: false,
                    italic: false,
                }],
                math_kind: None,
                math_tex: None,
            },
            StructuredLineRecord {
                text: "nominal share capital upto 1 lakh".to_string(),
                spans: vec![StructuredSpanRecord {
                    text: "nominal share capital upto 1 lakh".to_string(),
                    size: 10.0,
                    bold: false,
                    italic: false,
                }],
                math_kind: None,
                math_tex: None,
            },
        ];

        let rendered = render_structured_payload_markdown("paragraph", None, 0, &lines, None);
        assert_eq!(
            rendered[0],
            "i) Individual shareholders holding nominal share capital upto 1 lakh"
        );
    }

    #[test]
    fn render_list_still_normalizes_hierarchical_markers() {
        let lines = vec![StructuredLineRecord {
            text: "i) Item".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "i) Item".to_string(),
                size: 10.0,
                bold: false,
                italic: false,
            }],
            math_kind: None,
            math_tex: None,
        }];

        let rendered = render_structured_payload_markdown("list", None, 0, &lines, None);
        assert_eq!(rendered[0], "- Item");
    }

    #[test]
    fn render_list_preserves_uppercase_section_markers() {
        let lines = vec![StructuredLineRecord {
            text: "C. Shares held by Custodian for GDRs & ADRs -".to_string(),
            spans: vec![StructuredSpanRecord {
                text: "C. Shares held by Custodian for GDRs & ADRs -".to_string(),
                size: 10.0,
                bold: false,
                italic: false,
            }],
            math_kind: None,
            math_tex: None,
        }];

        let rendered = render_structured_payload_markdown("list", None, 0, &lines, None);
        assert_eq!(rendered[0], "C. Shares held by Custodian for GDRs & ADRs -");
    }

    #[test]
    fn normalize_spaces_collapses_unicode_whitespace_without_regex() {
        assert_eq!(
            normalize_spaces("  i)\tIndividual\u{00a0}shareholders  "),
            "i) Individual shareholders"
        );
    }

    #[test]
    fn normalize_joined_parts_collapses_between_fragments() {
        let parts = vec![
            "  Before   math".to_string(),
            "\tand  after  ".to_string(),
            "  section".to_string(),
        ];
        assert_eq!(
            normalize_joined_parts(&parts),
            "Before math and after section"
        );
    }
}
