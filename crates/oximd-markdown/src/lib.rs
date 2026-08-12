mod code_detection;
mod code_fences;
mod code_language;
mod heading_markdown;
mod heading_repair;
mod markdown_readability;
mod prose_spacing;
mod table_rendering;
mod text_repair;

use std::sync::LazyLock;

use oximd_core::BlockKind;
use oximd_core::StructuredLineRecord;
use regex::Regex;

use code_detection::{
    code_line_flags, has_structural_code_signal, line_monospace_ratio,
    looks_like_code_continuation_line, looks_like_shell_command_signal,
};
use code_fences::{
    drop_code_fences_in_backmatter_index, fence_code_blocks, repair_unbalanced_code_fences,
    tidy_fenced_blocks,
};
use heading_repair::{
    compact_false_tabular_heading_runs, is_short_tabular_heading_label,
    looks_heading_continuation_fragment, merge_adjacent_markdown_heading_label_runs,
    merge_leading_markdown_heading_continuations, merge_leading_plain_title_continuation,
    normalize_markdown_heading_lines, promote_bold_heading_leads,
    repair_fragmented_markdown_heading_runs, repair_markdown_heading_word_continuations,
    strip_page_prefix_from_markdown_headings,
};
use markdown_readability::polish_markdown_for_ai_readability;

pub use code_detection::set_in_code_font;
pub use code_language::label_code_fences;
pub(crate) use heading_markdown::*;
pub use prose_spacing::tidy_prose_spacing;
pub(crate) use table_rendering::repair_markdown_table_cell_overrepairs;
pub use table_rendering::{estimate_table_row_capacity, render_markdown_table};
pub(crate) use text_repair::*;

static SENTENCE_END_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"[.!?]+$").unwrap());
static STRUCT_LIST_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:[-*+•○◦·]\s+|\d+[\.\)]\s+|[A-Za-z][\.\)]\s+)").unwrap());
static STRUCT_ISBN_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\bisbn(?:-1[03])?:?\s*(?:97[89][\s-]?)?[\dXx][\dXx\s-]*").unwrap()
});
static STRUCT_URLISH_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:https?://|www\.|[\w.+-]+@[\w.-]+\.\w+)").unwrap());
static STRUCT_PRICE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(?:US|CAN|EUR|GBP|R\$)?\s*[$€£]\s*\d").unwrap());
static URL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)(https?://[^\s<>]+|www\.[^\s<>]+)").unwrap());
static FOOTER_DASH_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[-–—]\s*[-–—]?\s*\d*\s*$").unwrap());
static FOOTER_PAGENUM_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^\d+\s*$").unwrap());
static FOOTER_PAGE_LABEL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^\s*#{0,6}\s*\*?\s*Page\s+\d+\s*\*?\s*$").unwrap());
static MARKDOWN_HEADING_PAGE_PREFIX_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(#{1,6})\s+Page\s+\d+\s+(.+)$").unwrap());
static FRONT_MATTER_PAGE_HEADER_PREFIX_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*\*{0,2}(?:[ivxlcdm]{2,8}|\d{1,4})\*{0,2}\s+(?:preface|foreword|contents|acknowledgments?|index)\b\s*").unwrap()
});
static FRONT_MATTER_HEADER_PAGE_LINE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)^\s*(?:preface|foreword|contents|acknowledgments?|index)\s+\*{0,2}(?:[ivxlcdm]{2,8}|\d{1,4})\*{0,2}\s*$").unwrap()
});
static FRONT_MATTER_PAGE_HEADER_SUFFIX_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\s+\*{0,2}(?:[ivxlcdm]{2,8}|\d{1,4})\*{0,2}\s+(?:preface|foreword|contents|acknowledgments?|index)\s*$").unwrap()
});
static FINALIZE_FOOTER_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^-+\s*-+\s*\d*$").unwrap());
static STRAY_QUOTE_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"^["'`“”‘’]+$"#).unwrap());
static MARKDOWN_LIST_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:[-*+]\s+|\d+\.\s+)").unwrap());
static HYHENATION_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b(\p{Alphabetic}{2,})([-\x{2010}\x{AD}])\n\s*(\p{Alphabetic}{2,})\b").unwrap()
});
static INLINE_HYPHENATION_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b(\p{Alphabetic}{2,})([-\x{2010}\x{AD}])\s+(\p{Alphabetic}{2,})\b").unwrap()
});
static DECORATIVE_RULE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[─-](?:\s*[─-]){5,}").unwrap());
static BULLET_PREFIX_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[•○◦·\-–—]\s+").unwrap());
static NUMBERED_PREFIX_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\d+)[\.\)]\s+").unwrap());
static LOOSE_NUMBERED_PREFIX_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\d+(?:\.\d+)*\.?\s+[A-Za-z]").unwrap());
static ALPHA_PREFIX_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^[a-z][\.\)]\s+").unwrap());
static INDEX_PAGE_REF_RE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r",\s*\d{1,4}\b").unwrap());
static CODE_KEYWORD_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^(?:fn|func|def|class|struct|enum|impl|interface|package|import|use|mod|let|const|var|type|pub|if|for|while|match|switch|case|return|break|continue|go|async|await)\b",
    )
    .unwrap()
});

pub fn starts_with_code_keyword(line: &str) -> bool {
    if !CODE_KEYWORD_RE.is_match(line) {
        return false;
    }
    let tokens = line.split_whitespace().count();
    let calls_something = line
        .as_bytes()
        .windows(2)
        .any(|pair| pair[1] == b'(' && (pair[0].is_ascii_alphanumeric() || pair[0] == b'_'));
    tokens <= 3
        || line.contains(['{', '}', '=', ';'])
        || line.contains("::")
        || line.contains("->")
        || (line.trim_end().ends_with(':') && tokens <= 8)
        || (calls_something && tokens <= 6)
}
static CODE_OPERATOR_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:==|!=|<=|>=|->|=>|::|:=|\+=|-=|\*=|/=|&&|\|\|)").unwrap());
static CODE_PROMPT_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(?:\$|>\s|PS>\s|C:\\|[\w.-]+@[\w.-]+[:$#])").unwrap());
static DOTTED_CALL_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\b[A-Za-z_][\w:]*\.[A-Za-z_][\w:]*\s*\(").unwrap());

pub fn render_structured_payload_markdown(
    kind: BlockKind,
    heading_level: Option<usize>,
    heading_line_count: usize,
    lines: &[StructuredLineRecord],
    table_grid: Option<&Vec<Vec<String>>>,
) -> Vec<String> {
    let rendered = render_payload_lines(kind, heading_level, heading_line_count, lines, table_grid);
    code_fences::vet_rendered_fences(rendered, kind == BlockKind::Code && set_in_code_font(lines))
}

fn render_payload_lines(
    kind: BlockKind,
    heading_level: Option<usize>,
    heading_line_count: usize,
    lines: &[StructuredLineRecord],
    table_grid: Option<&Vec<Vec<String>>>,
) -> Vec<String> {
    if kind == BlockKind::Furniture {
        return Vec::new();
    }

    if kind != BlockKind::Code && kind != BlockKind::Heading {
        if let Some(mixed) = render_box_drawing_mixed_block(lines) {
            return mixed;
        }
    }
    if let Some(grid) = table_grid {
        return render_markdown_table(grid.as_slice());
    }

    if kind == BlockKind::Caption {
        return render_caption_block(lines);
    }

    if kind == BlockKind::Footnote {
        return render_footnote_block(lines);
    }

    if kind == BlockKind::Code {
        if let Some(prose) = render_code_prompt_prose_artifact(lines) {
            return prose;
        }

        if let Some(inline) = render_single_inline_code_word(lines) {
            return inline;
        }

        if block_ends_with_prose_tail(lines) {
            if let Some(mixed_code_block) = render_mixed_code_block(lines) {
                return mixed_code_block;
            }
        }
        let explicit = render_explicit_code_block(lines);
        if !explicit.is_empty() {
            return explicit;
        }

        if let Some(mixed_code_block) = render_mixed_code_block(lines) {
            return mixed_code_block;
        }
        return Vec::new();
    }

    if kind != BlockKind::Heading && kind != BlockKind::List {
        if let Some(mixed_code_block) = render_mixed_code_block(lines) {
            return mixed_code_block;
        }
        if let Some(code_block) = render_code_block(lines) {
            return code_block;
        }
    }

    if lines.len() == 1 && is_plain_line_record(&lines[0]) {
        let line_text = lines[0].text.as_str();
        if kind == BlockKind::Heading {
            let level = heading_level.unwrap_or(2);
            let heading_text = heading_markdown_from_text(line_text);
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
        .map(render_structured_line_record_or_text)
        .filter(|line| !line.trim().is_empty())
        .collect();
    if rendered_lines.is_empty() {
        return Vec::new();
    }

    if kind != BlockKind::Heading
        && lines
            .iter()
            .any(|line| line.math_kind.as_deref() == Some("display"))
    {
        return render_mixed_math_block(lines);
    }

    if kind == BlockKind::Heading {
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
        let para = normalize_rendered_lines_text(&tail_lines, BlockKind::Paragraph);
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

fn render_box_drawing_mixed_block(lines: &[StructuredLineRecord]) -> Option<Vec<String>> {
    if lines
        .iter()
        .any(|line| line.math_kind.as_deref() == Some("display"))
    {
        return None;
    }
    let rendered: Vec<String> = lines
        .iter()
        .map(render_structured_line_record_or_text)
        .filter(|line| !line.trim().is_empty())
        .collect();
    let pieces = table_rendering::extract_box_drawing_table_pieces(&rendered)?;
    let mut out = Vec::new();
    for piece in pieces {
        match piece {
            table_rendering::BoxDrawingPiece::Prose(prose_lines) => {
                let para = normalize_rendered_lines_text(&prose_lines, BlockKind::Paragraph);
                if !para.trim().is_empty() {
                    out.push(para);
                    out.push(String::new());
                }
            }
            table_rendering::BoxDrawingPiece::Table(grid) => {
                out.extend(render_markdown_table(grid.as_slice()));
            }
        }
    }
    if out.is_empty() { None } else { Some(out) }
}

fn render_caption_block(lines: &[StructuredLineRecord]) -> Vec<String> {
    let rendered_lines: Vec<String> = lines
        .iter()
        .map(render_structured_line_record_or_text)
        .filter(|line| !line.trim().is_empty())
        .collect();
    let text = normalize_rendered_lines_text(&rendered_lines, BlockKind::Caption);
    let text = text.trim().trim_matches('*').trim();
    if text.is_empty() {
        Vec::new()
    } else {
        vec![format!("*{}*", text), String::new()]
    }
}

fn render_footnote_block(lines: &[StructuredLineRecord]) -> Vec<String> {
    let rendered_lines: Vec<String> = lines
        .iter()
        .map(render_structured_line_record_or_text)
        .filter(|line| !line.trim().is_empty())
        .collect();
    let text = normalize_rendered_lines_text(&rendered_lines, BlockKind::Footnote);
    if text.is_empty() {
        return Vec::new();
    }
    text.lines()
        .map(|line| format!("> {}", line.trim()))
        .chain(std::iter::once(String::new()))
        .collect()
}

fn render_structured_line_record_or_text(line: &StructuredLineRecord) -> String {
    let rendered = render_structured_line_record(line);
    if rendered.trim().is_empty() {
        line.text.trim().to_string()
    } else {
        rendered
    }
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
                let para = normalize_rendered_lines_text(&paragraph_buffer, BlockKind::Paragraph);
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
        let para = normalize_rendered_lines_text(&paragraph_buffer, BlockKind::Paragraph);
        if !para.trim().is_empty() {
            out.push(para);
            out.push(String::new());
        }
    }

    out
}

fn render_mixed_code_block(lines: &[StructuredLineRecord]) -> Option<Vec<String>> {
    if lines.is_empty()
        || lines
            .iter()
            .any(|line| line.math_kind.is_some() || line.math_tex.is_some())
    {
        return None;
    }

    let mut base_code_flags = Vec::with_capacity(lines.len());
    let mut codeish_flags = Vec::with_capacity(lines.len());
    let mut base_code_count = 0usize;
    let mut continuation_count = 0usize;
    let mut prose_count = 0usize;
    for line in lines {
        let raw = line.text.trim_end();
        if raw.trim().is_empty() {
            base_code_flags.push(false);
            continue;
        }
        let mono_ratio = line_monospace_ratio(line);
        let (is_code, _) = code_line_flags(raw, mono_ratio);
        if looks_like_code_continuation_line(raw) {
            continuation_count += 1;
        }
        if is_code {
            base_code_count += 1;
        } else {
            prose_count += 1;
        }
        base_code_flags.push(is_code);
    }

    let mixed_anchor = base_code_count >= 2
        || (base_code_count >= 1
            && continuation_count > 0
            && lines.iter().any(|line| line_monospace_ratio(line) >= 0.6));
    if !mixed_anchor || prose_count == 0 {
        return None;
    }

    for (index, line) in lines.iter().enumerate() {
        let raw = line.text.trim_end();
        let stripped = raw.trim();
        if stripped.is_empty() {
            codeish_flags.push(false);
            continue;
        }
        let previous_base = base_code_flags[..index]
            .iter()
            .rev()
            .copied()
            .find(|flag| *flag);
        let next_base = base_code_flags
            .iter()
            .skip(index + 1)
            .copied()
            .find(|flag| *flag);
        let codeish = base_code_flags[index]
            || (looks_like_code_continuation_line(raw)
                && (previous_base == Some(true) || next_base == Some(true)));
        codeish_flags.push(codeish);
    }

    let mut out = Vec::new();
    let mut prose_buffer = Vec::new();
    let mut code_buffer = Vec::new();

    let flush_prose = |out: &mut Vec<String>, prose_buffer: &mut Vec<String>| {
        if prose_buffer.is_empty() {
            return;
        }
        let para = normalize_rendered_lines_text(prose_buffer, BlockKind::Paragraph);
        if !para.trim().is_empty() {
            out.push(para);
            out.push(String::new());
        }
        prose_buffer.clear();
    };

    let flush_code = |out: &mut Vec<String>, code_buffer: &mut Vec<String>| {
        if code_buffer.is_empty() {
            return;
        }
        out.push(code_fence_open(code_buffer.as_slice()));
        out.append(code_buffer);
        out.push("```".to_string());
        out.push(String::new());
    };

    for (index, line) in lines.iter().enumerate() {
        let raw = line.text.trim_end();
        let stripped = raw.trim();
        if stripped.is_empty() {
            let prev_code = index > 0 && codeish_flags[index - 1];
            let next_code = codeish_flags
                .iter()
                .skip(index + 1)
                .copied()
                .find(|flag| *flag);
            if !code_buffer.is_empty() && prev_code && next_code == Some(true) {
                code_buffer.push(String::new());
            } else {
                flush_prose(&mut out, &mut prose_buffer);
                flush_code(&mut out, &mut code_buffer);
            }
            continue;
        }

        if codeish_flags[index] {
            flush_prose(&mut out, &mut prose_buffer);
            code_buffer.push(raw.to_string());
        } else {
            flush_code(&mut out, &mut code_buffer);
            let rendered = render_structured_line_record(line);
            if !rendered.trim().is_empty() {
                prose_buffer.push(rendered);
            }
        }
    }

    flush_prose(&mut out, &mut prose_buffer);
    flush_code(&mut out, &mut code_buffer);
    Some(out)
}

fn block_ends_with_prose_tail(lines: &[StructuredLineRecord]) -> bool {
    let Some(last) = lines.iter().rev().find(|line| !line.text.trim().is_empty()) else {
        return false;
    };
    let text = last.text.trim();
    if text.len() < 20 || !text.ends_with(['.', '!', '?']) {
        return false;
    }
    if text.contains(['{', '}', ';', '=', '<', '>']) {
        return false;
    }
    if !text.chars().next().is_some_and(char::is_uppercase)
        && !text
            .chars()
            .next()
            .is_some_and(|ch| ch.is_ascii_lowercase())
    {
        return false;
    }
    let alpha_words = text
        .split_whitespace()
        .filter(|word| word.chars().filter(char::is_ascii_alphabetic).count() >= 2)
        .count();
    alpha_words >= 5 && !code_line_flags(text, line_monospace_ratio(last)).0
}

fn render_single_inline_code_word(lines: &[StructuredLineRecord]) -> Option<Vec<String>> {
    let non_empty: Vec<&str> = lines
        .iter()
        .map(|line| line.text.trim())
        .filter(|text| !text.is_empty())
        .collect();
    let [word] = non_empty.as_slice() else {
        return None;
    };
    let is_single_plain_token = word.chars().count() <= 24
        && !word.contains(char::is_whitespace)
        && word.chars().any(|ch| ch.is_alphabetic())
        && word
            .chars()
            .all(|ch| ch.is_alphanumeric() || matches!(ch, '_' | '.' | ':' | '-'));
    if !is_single_plain_token {
        return None;
    }
    Some(vec![format!("`{word}`"), String::new()])
}

fn render_explicit_code_block(lines: &[StructuredLineRecord]) -> Vec<String> {
    if lines.is_empty()
        || lines
            .iter()
            .any(|line| line.math_kind.is_some() || line.math_tex.is_some())
    {
        return Vec::new();
    }

    let rendered = lines
        .iter()
        .map(|line| line.text.trim_end().to_string())
        .collect::<Vec<_>>();
    if rendered.iter().all(|line| line.trim().is_empty()) {
        return Vec::new();
    }

    let mut out = Vec::with_capacity(rendered.len() + 3);
    out.push(code_fence_open(rendered.as_slice()));
    out.extend(rendered);
    out.push("```".to_string());
    out.push(String::new());
    out
}

fn render_code_prompt_prose_artifact(lines: &[StructuredLineRecord]) -> Option<Vec<String>> {
    if lines.len() < 5 {
        return None;
    }

    let mut prompt_markers = 0usize;
    let mut prose_fragments = 0usize;
    let mut fragments = Vec::with_capacity(lines.len());

    for line in lines {
        if line.math_kind.is_some() || line.math_tex.is_some() {
            return None;
        }
        if line_monospace_ratio(line) >= 0.35 {
            return None;
        }

        let trimmed = line.text.trim();
        if trimmed.is_empty() {
            continue;
        }
        if is_prompt_marker_only(trimmed) {
            prompt_markers += 1;
            fragments.push(trimmed.to_string());
            continue;
        }
        if looks_like_shell_command_signal(trimmed) {
            return None;
        }
        if has_structural_code_signal(trimmed) && !CODE_KEYWORD_RE.is_match(trimmed) {
            return None;
        }
        if !looks_like_prompt_prose_fragment(trimmed) {
            return None;
        }
        prose_fragments += 1;
        fragments.push(trimmed.to_string());
    }

    if prompt_markers == 0 || prose_fragments < 4 {
        return None;
    }

    let paragraph =
        normalize_simple_rendered_line_text(fragments.join(" ").as_str(), BlockKind::Paragraph);
    (!paragraph.is_empty()).then(|| vec![paragraph, String::new()])
}

fn is_prompt_marker_only(line: &str) -> bool {
    matches!(line.trim(), "$" | "#" | ">")
}

fn looks_like_prompt_prose_fragment(line: &str) -> bool {
    let alpha = line.chars().filter(|ch| ch.is_alphabetic()).count();
    if alpha == 0 {
        return false;
    }
    let symbolic = line
        .chars()
        .filter(|ch| !ch.is_alphanumeric() && !ch.is_whitespace())
        .count();
    alpha >= 2 && symbolic <= alpha / 2 + 3
}

fn render_code_block(lines: &[StructuredLineRecord]) -> Option<Vec<String>> {
    if lines.is_empty() {
        return None;
    }
    if lines
        .iter()
        .any(|line| line.math_kind.is_some() || line.math_tex.is_some())
    {
        return None;
    }

    let mut non_empty = 0usize;
    let mut code_lines = 0usize;
    let mut strong_lines = 0usize;
    let mut structural_lines = 0usize;
    let mut rendered: Vec<String> = Vec::with_capacity(lines.len());

    for line in lines {
        let raw = line.text.trim_end();
        if raw.trim().is_empty() {
            rendered.push(String::new());
            continue;
        }
        non_empty += 1;
        if has_structural_code_signal(raw.trim_start()) {
            structural_lines += 1;
        }
        let mono_ratio = line_monospace_ratio(line);
        let (is_code, is_strong) = code_line_flags(raw, mono_ratio);
        if is_code {
            code_lines += 1;
        }
        if is_strong {
            strong_lines += 1;
        }
        rendered.push(raw.to_string());
    }

    if non_empty < 2 {
        return None;
    }
    if structural_lines == 0 {
        return None;
    }
    let ratio = code_lines as f64 / non_empty as f64;
    if ratio < 0.6 && strong_lines < 2 {
        return None;
    }

    let mut out = Vec::with_capacity(rendered.len() + 3);
    out.push(code_fence_open(rendered.as_slice()));
    out.extend(rendered);
    out.push("```".to_string());
    out.push(String::new());
    Some(out)
}

fn code_fence_open(lines: &[String]) -> String {
    let language = code_language::detect_code_language(lines.iter().map(String::as_str));
    format!(
        "```{}",
        language.map_or("", code_language::CodeLanguage::tag)
    )
}

pub fn finalize_markdown_output(
    markdown: &str,
    defragment_short: bool,
    orphan_max_len: usize,
) -> String {
    finalize_markdown_output_with_options(
        markdown,
        defragment_short,
        orphan_max_len,
        FinalizeMarkdownOptions::default(),
    )
}

pub fn repair_plain_text_for_structured_output(text: &str) -> String {
    let mut repaired_lines = Vec::new();
    for line in text.lines() {
        repaired_lines.push(normalize_spaces(&tighten_punctuation_spacing(line)));
    }
    repaired_lines.join("\n")
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct FinalizeMarkdownOptions {
    pub compact_for_ai: bool,
    pub large_document_scale: bool,
}

fn timed_finalize_pass<T>(name: &str, f: impl FnOnce() -> T) -> T {
    static ENABLED: LazyLock<bool> =
        LazyLock::new(|| std::env::var_os("OXIMD_PHASE_TIMINGS").is_some());
    if !*ENABLED {
        return f();
    }
    let started = std::time::Instant::now();
    let value = f();
    let elapsed = started.elapsed().as_millis();
    if elapsed > 0 {
        eprintln!("[oximd-timing] render.{name}: {elapsed} ms");
    }
    value
}

pub fn finalize_markdown_output_with_options(
    markdown: &str,
    defragment_short: bool,
    orphan_max_len: usize,
    options: FinalizeMarkdownOptions,
) -> String {
    let mut text = timed_finalize_pass("collapse_blank_runs", || {
        collapse_markdown_blank_runs(markdown)
    });
    if defragment_short && may_have_orphan_fragment(text.as_str(), orphan_max_len) {
        text = timed_finalize_pass("defragment_orphans", || {
            defragment_orphans_text(&text, orphan_max_len)
        });
    }
    if may_have_fragmented_markdown_heading_runs(text.as_str()) {
        text = timed_finalize_pass("heading_runs", || {
            repair_fragmented_markdown_heading_runs(&text)
        });
    }
    if may_have_leading_markdown_heading_continuation(text.as_str()) {
        text = timed_finalize_pass("heading_continuations", || {
            merge_leading_markdown_heading_continuations(&text)
        });
    }
    if may_have_promotable_bold_heading_leads(text.as_str()) {
        text = timed_finalize_pass("bold_heading_leads", || promote_bold_heading_leads(&text));
    }
    if may_have_false_tabular_heading_runs(text.as_str()) {
        text = timed_finalize_pass("false_tabular_headings", || {
            compact_false_tabular_heading_runs(&text)
        });
    }
    let filtered = if may_have_finalize_footer_noise(text.as_str()) {
        text.lines()
            .filter(|line| {
                let trimmed = line.trim();
                !(trimmed != "---" && FINALIZE_FOOTER_RE.is_match(trimmed))
            })
            .collect::<Vec<_>>()
            .join("\n")
    } else {
        text
    };
    let sanitized = timed_finalize_pass("sanitize_c1", || sanitize_c1_control_text(&filtered));
    let prose_normalized = timed_finalize_pass("normalize_plain_1", || {
        normalize_plain_markdown_lines(&sanitized)
    });
    let prose_normalized = if may_have_bookish_markdown_artifacts(prose_normalized.as_str()) {
        timed_finalize_pass("bookish_artifacts", || {
            cleanup_bookish_markdown_artifacts(&prose_normalized)
        })
    } else {
        prose_normalized
    };
    let prose_normalized = if may_have_sparse_markdown_fragment_run(prose_normalized.as_str()) {
        collapse_sparse_markdown_fragment_runs(&prose_normalized)
    } else {
        prose_normalized
    };
    let prose_normalized = if options.large_document_scale {
        timed_finalize_pass("merge_fragmented_1", || {
            normalize_plain_markdown_lines(&merge_fragmented_plain_markdown_blocks(
                &prose_normalized,
            ))
        })
    } else if may_have_fragmented_plain_markdown_blocks(prose_normalized.as_str()) {
        timed_finalize_pass("merge_fragmented_1", || {
            normalize_plain_markdown_lines(&merge_fragmented_plain_markdown_blocks(
                &prose_normalized,
            ))
        })
    } else {
        prose_normalized
    };
    let collapsed = if may_have_space_before_punctuation(prose_normalized.as_str()) {
        code_fences::map_prose_lines(&prose_normalized, tighten_space_before_punctuation)
    } else {
        prose_normalized
    };
    let fenced = if may_have_code_fence_candidates(collapsed.as_str()) {
        timed_finalize_pass("fence_code_blocks", || fence_code_blocks(&collapsed))
    } else {
        collapsed
    };
    let fenced = if fenced.contains("```") {
        timed_finalize_pass("unfence_passes", || {
            let fenced = tidy_fenced_blocks(&fenced);
            drop_code_fences_in_backmatter_index(&fenced)
        })
    } else {
        fenced
    };
    let fenced = if may_have_sparse_markdown_fragment_run(fenced.as_str()) {
        collapse_sparse_markdown_fragment_runs(&fenced)
    } else {
        fenced
    };
    let fenced = if may_have_plain_hard_break_run(fenced.as_str()) {
        unwrap_plain_hard_break_runs(&fenced)
    } else {
        fenced
    };
    let fenced = if may_have_fragmented_plain_markdown_blocks(fenced.as_str())
        && !options.large_document_scale
    {
        timed_finalize_pass("merge_fragmented_2", || {
            normalize_plain_markdown_lines(&merge_fragmented_plain_markdown_blocks(&fenced))
        })
    } else {
        fenced
    };
    let compacted = if options.compact_for_ai {
        compact_markdown_for_ai(&fenced)
    } else {
        fenced
    };
    let repaired = if compacted.contains("```") {
        repair_unbalanced_code_fences(&compacted)
    } else {
        compacted
    };
    let polished = if !options.large_document_scale
        && may_have_polish_markdown_candidates(repaired.as_str())
    {
        timed_finalize_pass("polish_readability", || {
            polish_markdown_for_ai_readability(&repaired)
        })
    } else {
        repaired
    };
    let normalized = if !options.large_document_scale
        && may_need_plain_markdown_normalization(polished.as_str())
    {
        timed_finalize_pass("normalize_plain_2", || {
            normalize_plain_markdown_lines(&polished)
        })
    } else {
        polished
    };
    let normalized = if may_have_markdown_heading_page_prefix(normalized.as_str()) {
        strip_page_prefix_from_markdown_headings(&normalized)
    } else {
        normalized
    };
    let normalized = normalize_markdown_heading_lines(&normalized);
    let normalized = if may_have_markdown_heading_word_continuation(normalized.as_str()) {
        repair_markdown_heading_word_continuations(&normalized)
    } else {
        normalized
    };
    let normalized = if may_have_leading_plain_title_continuation(normalized.as_str()) {
        merge_leading_plain_title_continuation(&normalized)
    } else {
        normalized
    };
    let normalized = normalized.trim().to_string();
    let normalized = merge_adjacent_markdown_heading_label_runs(&normalized);
    let normalized = normalize_fused_markdown_bullet_lines(&normalized);
    normalize_markdown_heading_lines(&normalized)
        .trim()
        .to_string()
}

fn may_have_orphan_fragment(text: &str, max_len: usize) -> bool {
    let mut previous_blank = false;
    let mut previous_line_seen = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            previous_blank = previous_line_seen;
            previous_line_seen = true;
            continue;
        }
        if previous_blank
            && trimmed.chars().count() <= max_len
            && !trimmed.starts_with('#')
            && trimmed != "---"
            && !is_list_line_text(trimmed)
            && !STRUCT_LIST_RE.is_match(trimmed)
        {
            return true;
        }
        previous_blank = false;
        previous_line_seen = true;
    }
    false
}

fn may_have_fragmented_markdown_heading_runs(text: &str) -> bool {
    let mut previous_heading: Option<(usize, String)> = None;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((level, body)) = parse_markdown_heading_line(trimmed) else {
            previous_heading = None;
            continue;
        };
        if let Some((previous_level, previous_body)) = previous_heading.as_ref() {
            if *previous_level == level
                && should_merge_markdown_heading_fragments(previous_body.as_str(), body)
            {
                return true;
            }
        }
        previous_heading = Some((level, body.trim().to_string()));
    }
    false
}

fn may_have_leading_plain_title_continuation(text: &str) -> bool {
    let mut blocks = text
        .split("\n\n")
        .map(str::trim)
        .filter(|block| !block.is_empty());
    let Some(first) = blocks.next() else {
        return false;
    };
    let Some(second) = blocks.next() else {
        return false;
    };
    let Some((_, body)) = parse_markdown_heading_line(first) else {
        return false;
    };
    body.split_whitespace().last().is_some_and(|last| {
        matches!(
            last.to_ascii_lowercase().as_str(),
            "and" | "&" | "de" | "da" | "do" | "dos" | "das" | "for" | "of" | "to" | "with"
        )
    }) && second.lines().count() == 1
        && parse_markdown_heading_line(second).is_none()
}

fn may_have_leading_markdown_heading_continuation(text: &str) -> bool {
    let mut blocks = text
        .split("\n\n")
        .map(str::trim)
        .filter(|block| !block.is_empty());
    let Some(first) = blocks.next() else {
        return false;
    };
    let Some(second) = blocks.next() else {
        return false;
    };
    let Some((first_level, first_body)) = parse_markdown_heading_line(first) else {
        return false;
    };
    let Some((second_level, second_body)) = parse_markdown_heading_line(second) else {
        return false;
    };
    first_level == second_level
        && looks_heading_continuation_fragment(
            normalize_heading_markdown(first_body).as_str(),
            normalize_heading_markdown(second_body).as_str(),
        )
}

fn may_have_promotable_bold_heading_leads(text: &str) -> bool {
    text.contains("**")
        && text.lines().any(|line| {
            let trimmed = line.trim();
            let Some((title, _)) = split_leading_bold_heading(trimmed) else {
                return false;
            };
            is_promotable_bold_heading(normalize_heading_markdown(&title).as_str())
        })
}

fn may_have_false_tabular_heading_runs(text: &str) -> bool {
    let mut run = 0usize;
    for block in text
        .split("\n\n")
        .map(str::trim)
        .filter(|block| !block.is_empty())
    {
        if let Some((_, body)) = parse_markdown_heading_line(block) {
            if is_short_tabular_heading_label(body) {
                run += 1;
                if run >= 3 {
                    return true;
                }
                continue;
            }
        }
        run = 0;
    }
    false
}

fn may_have_finalize_footer_noise(text: &str) -> bool {
    text.contains("--") || text.contains("- -")
}

fn may_have_bookish_markdown_artifacts(text: &str) -> bool {
    text.lines().any(|line| {
        let trimmed = line.trim();
        FRONT_MATTER_HEADER_PAGE_LINE_RE.is_match(trimmed)
            || FRONT_MATTER_PAGE_HEADER_PREFIX_RE.is_match(trimmed)
            || FRONT_MATTER_PAGE_HEADER_SUFFIX_RE.is_match(trimmed)
            || FOOTER_PAGE_LABEL_RE.is_match(trimmed)
            || is_isolated_front_matter_page_marker_line(trimmed)
            || is_front_matter_running_header_line(trimmed)
            || DECORATIVE_RULE_RE.is_match(trimmed)
            || is_short_running_heading_fragment(trimmed)
    })
}

fn may_have_sparse_markdown_fragment_run(text: &str) -> bool {
    let mut in_code_fence = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code_fence = !in_code_fence;
            continue;
        }
        if in_code_fence || trimmed.is_empty() {
            continue;
        }
        if sparse_markdown_fragment_text(trimmed).is_some() {
            return true;
        }
    }
    false
}

fn may_have_fragmented_plain_markdown_blocks(text: &str) -> bool {
    let mut previous: Option<&str> = None;
    let mut pending_blank = false;
    let mut in_code_fence = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code_fence = !in_code_fence;
            previous = None;
            pending_blank = false;
            continue;
        }
        if in_code_fence {
            continue;
        }
        if trimmed.is_empty() {
            pending_blank = true;
            continue;
        }
        if pending_blank
            && previous.is_some_and(|candidate| {
                merge_plain_markdown_fragments(candidate, trimmed).is_some()
            })
        {
            return true;
        }
        previous = Some(trimmed);
        pending_blank = false;
    }
    false
}

fn may_have_space_before_punctuation(text: &str) -> bool {
    let mut previous_space = false;
    for ch in text.chars() {
        if matches!(ch, ',' | '.' | ';' | ':' | '?' | '!') && previous_space {
            return true;
        }
        previous_space = matches!(ch, ' ' | '\t');
    }
    false
}

fn may_have_code_fence_candidates(text: &str) -> bool {
    text.lines().any(|line| code_line_flags(line, 0.0).0)
}

fn may_have_plain_hard_break_run(text: &str) -> bool {
    let mut run = 0usize;
    let mut in_code_fence = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code_fence = !in_code_fence;
            run = 0;
            continue;
        }
        if in_code_fence || trimmed.is_empty() || !is_plain_markdown_reflow_candidate(trimmed) {
            run = 0;
            continue;
        }
        run += 1;
        if run >= 2 {
            return true;
        }
    }
    false
}

fn may_have_polish_markdown_candidates(text: &str) -> bool {
    text.contains("```")
        || text
            .lines()
            .take(3)
            .any(|line| line.trim_start().starts_with("**"))
        || may_need_plain_markdown_normalization(text)
}

fn may_need_plain_markdown_normalization(text: &str) -> bool {
    text.lines().any(|line| {
        let trimmed = line.trim();
        !(trimmed.is_empty()
            || trimmed.starts_with('|')
            || trimmed.starts_with('#')
            || trimmed.starts_with('>')
            || is_markdown_bullet_list_item(trimmed))
            && may_have_common_prose_spacing_issue(trimmed)
    })
}

fn may_have_common_prose_spacing_issue(text: &str) -> bool {
    text.contains("  ")
        || text.contains("howmany")
        || text.contains("Howmany")
        || text.contains("start$. with")
        || text.contains("$ s")
        || text.contains("and#")
        || text.contains("convention:$")
        || text.contains("Commandline")
        || text.contains("commandline")
        || text.contains("suc has")
        || text.contains(" sthe")
        || text.contains(" san")
        || text.contains(" sin")
        || text.contains(" sone")
        || text.contains("atleast")
        || text.contains("TheC")
        || text.contains("bitprogram")
        || text.contains("arithmetic a lly")
        || text.contains("**")
        || text.contains(" -")
        || text.contains("- ")
        || text.contains('\'')
        || text.contains('"')
        || text.contains('(')
        || text.chars().any(is_special_spacing_character)
        || has_leader_dot_run(text)
        || has_sentence_punctuation_without_space(text)
        || has_alpha_token_repair_candidate(text)
}

fn has_leader_dot_run(text: &str) -> bool {
    let mut run = 0usize;
    for ch in text.chars() {
        if is_leader_dot(ch) {
            run += 1;
            if run >= 4 {
                return true;
            }
        } else {
            run = 0;
        }
    }
    false
}

fn has_sentence_punctuation_without_space(text: &str) -> bool {
    let mut chars = text.chars();
    let Some(mut previous) = chars.next() else {
        return false;
    };
    for current in chars {
        if matches!(previous, '.' | '!' | '?') && current.is_ascii_alphabetic() {
            return true;
        }
        previous = current;
    }
    false
}

fn has_alpha_token_repair_candidate(text: &str) -> bool {
    text.split_whitespace().any(|token| {
        let (_, core, suffix) = split_token_affixes(token);
        if core.len() < 4 || !core.chars().all(|ch| ch.is_ascii_alphabetic()) {
            return false;
        }
        core.starts_with('I')
            || core.eq("z")
            || core.contains("Rust")
            || core.contains("GitHub")
            || core.contains("Chapter")
            || core.contains("Section")
            || core.to_ascii_lowercase().contains("thatwas")
            || core.to_ascii_lowercase().contains("willbe")
            || core.to_ascii_lowercase().contains("usedto")
            || core.to_ascii_lowercase().contains("upto")
            || core.to_ascii_lowercase().contains("nowwe")
            || core.to_ascii_lowercase().starts_with("the")
            || core.to_ascii_lowercase().starts_with("high")
            || core.to_ascii_lowercase().starts_with("low")
            || suffix.starts_with('-')
    })
}

fn compact_markdown_for_ai(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut out: Vec<String> = Vec::with_capacity(lines.len());
    let mut in_code_fence = false;

    for (index, line) in lines.iter().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code_fence = !in_code_fence;
            out.push(trimmed.to_string());
            continue;
        }
        if in_code_fence {
            out.push(line.to_string());
            continue;
        }
        if trimmed.is_empty() {
            let previous = out
                .iter()
                .rev()
                .find(|candidate| !candidate.trim().is_empty())
                .map(|candidate| candidate.trim());
            let next = lines
                .iter()
                .skip(index + 1)
                .map(|candidate| candidate.trim())
                .find(|candidate| !candidate.is_empty());
            if should_drop_compact_ai_blank(previous, next) {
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

fn is_markdown_list_item(line: &str) -> bool {
    let trimmed = line.trim_start();
    MARKDOWN_LIST_RE.is_match(trimmed)
        || trimmed.starts_with("- ")
        || trimmed.starts_with("* ")
        || trimmed.starts_with("+ ")
}

fn is_markdown_bullet_list_item(line: &str) -> bool {
    let trimmed = line.trim_start();
    trimmed.starts_with("- ") || trimmed.starts_with("* ") || trimmed.starts_with("+ ")
}

fn line_looks_like_sparse_prose_spacing(line: &str) -> bool {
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

fn is_markdown_table_line(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.starts_with('|') && trimmed.ends_with('|')
}

fn is_markdown_heading_line(line: &str) -> bool {
    parse_markdown_heading_line(line.trim()).is_some()
}

fn normalize_plain_markdown_lines(text: &str) -> String {
    let mut out = Vec::new();
    let mut in_code_fence = false;

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            in_code_fence = !in_code_fence;
            out.push(line.to_string());
            continue;
        }

        if !in_code_fence {
            if let Some(normalized) = normalize_fused_markdown_bullet_line(line) {
                out.push(normalized);
                continue;
            }
        }

        if in_code_fence
            || trimmed.is_empty()
            || trimmed.starts_with('|')
            || trimmed.starts_with('#')
            || trimmed.starts_with('>')
            || is_markdown_bullet_list_item(trimmed)
            || (line_has_hard_code_signal_for_reflow(trimmed)
                && !line_looks_like_sparse_prose_spacing(trimmed))
        {
            out.push(line.to_string());
            continue;
        }

        out.push(normalize_spaces(&tighten_punctuation_spacing(line)));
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
    let first = rest.chars().next()?;
    if !(first.is_ascii_alphanumeric() || first == '\'' || first == '"' || first == '`') {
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

fn normalize_fused_markdown_bullet_lines(text: &str) -> String {
    let mut changed = false;
    let mut in_code_fence = false;
    let lines = text
        .lines()
        .map(|line| {
            let trimmed = line.trim();
            if trimmed.starts_with("```") {
                in_code_fence = !in_code_fence;
                return line.to_string();
            }
            if in_code_fence {
                return line.to_string();
            }
            if let Some(normalized) = normalize_fused_markdown_bullet_line(line) {
                changed = true;
                normalized
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>();
    if changed {
        lines.join("\n")
    } else {
        text.to_string()
    }
}

fn cleanup_bookish_markdown_artifacts(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let mut out = Vec::new();
    let mut after_page_marker = false;
    let mut index = 0usize;

    while index < lines.len() {
        let line = lines[index];
        let trimmed = line.trim();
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

        if let Some((next_index, compact)) =
            short_running_heading_fragment_run(lines.as_slice(), index)
        {
            if after_page_marker || has_recent_matching_heading(lines.as_slice(), index, &compact) {
                index = next_index;
                continue;
            }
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

fn is_isolated_front_matter_page_marker_line(line: &str) -> bool {
    let body = strip_markdown_probe_chars(line).trim().to_string();
    if body.is_empty() {
        return false;
    }
    if body.chars().all(|ch| ch.is_ascii_digit()) {
        return body.chars().count() <= 4;
    }
    looks_roman_page_label(body.as_str()) && body.chars().count() >= 2
}

fn is_front_matter_running_header_line(line: &str) -> bool {
    let body = strip_markdown_probe_chars(line).trim().to_ascii_lowercase();
    matches!(
        body.as_str(),
        "preface" | "foreword" | "contents" | "acknowledgment" | "acknowledgments" | "index"
    )
}

fn strip_inline_front_matter_page_header(line: &str) -> String {
    let without_prefix = FRONT_MATTER_PAGE_HEADER_PREFIX_RE
        .replace(line, "")
        .to_string();
    let without_suffix = FRONT_MATTER_PAGE_HEADER_SUFFIX_RE
        .replace(without_prefix.as_str(), "")
        .to_string();
    if without_suffix == line {
        line.to_string()
    } else {
        without_suffix.trim().to_string()
    }
}

fn collapse_sparse_markdown_fragment_runs(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut run: Vec<(String, String)> = Vec::new();
    let mut in_code_fence = false;

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            flush_sparse_markdown_fragment_run(&mut out, &mut run, None);
            in_code_fence = !in_code_fence;
            out.push(line.to_string());
            continue;
        }

        if in_code_fence {
            flush_sparse_markdown_fragment_run(&mut out, &mut run, None);
            out.push(line.to_string());
            continue;
        }

        if trimmed.is_empty() {
            if run.is_empty() && !out.last().is_some_and(|candidate| candidate.is_empty()) {
                out.push(String::new());
            }
            continue;
        }

        if let Some(fragment) = sparse_markdown_fragment_text(trimmed) {
            run.push((line.to_string(), fragment));
            continue;
        }

        if flush_sparse_markdown_fragment_run(&mut out, &mut run, Some(trimmed)) {
            continue;
        }
        out.push(line.to_string());
    }

    let _ = flush_sparse_markdown_fragment_run(&mut out, &mut run, None);
    out.join("\n")
}

fn flush_sparse_markdown_fragment_run(
    out: &mut Vec<String>,
    run: &mut Vec<(String, String)>,
    next_line: Option<&str>,
) -> bool {
    if run.is_empty() {
        return false;
    }

    if run.len() == 1 {
        out.push(run.pop().map(|(original, _)| original).unwrap_or_default());
        return false;
    }

    let joined = normalize_spaces(
        &run.iter()
            .map(|(_, normalized)| normalized.as_str())
            .collect::<Vec<_>>()
            .join(" "),
    );
    run.clear();

    if let Some(next_line) = next_line {
        if let Some(merged) = merge_plain_markdown_fragments(&joined, next_line) {
            out.push(merged);
            return true;
        }
    }

    out.push(joined);
    false
}

fn merge_fragmented_plain_markdown_blocks(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut pending_blank = false;
    let mut in_code_fence = false;

    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("```") {
            if pending_blank && !out.last().is_some_and(|line| line.is_empty()) {
                out.push(String::new());
            }
            pending_blank = false;
            in_code_fence = !in_code_fence;
            out.push(line.to_string());
            continue;
        }

        if trimmed.is_empty() {
            pending_blank = true;
            continue;
        }

        if !in_code_fence && pending_blank {
            if let Some(previous) = out.last_mut() {
                if let Some(merged) = merge_plain_markdown_fragments(previous, trimmed) {
                    *previous = merged;
                    pending_blank = false;
                    continue;
                }
            }
        }

        if pending_blank && !out.last().is_some_and(|line| line.is_empty()) {
            out.push(String::new());
        }
        pending_blank = false;
        out.push(line.to_string());
    }

    out.join("\n")
}

fn is_short_running_heading_fragment(line: &str) -> bool {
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

fn should_drop_duplicate_heading_fragment(lines: &[&str], index: usize) -> bool {
    let Some((_, body)) = parse_markdown_heading_line(lines[index]) else {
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
        let Some((_, next_body)) = parse_markdown_heading_line(trimmed) else {
            continue;
        };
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

fn short_running_heading_fragment_run(lines: &[&str], start: usize) -> Option<(usize, String)> {
    if start >= lines.len() || !is_short_running_heading_fragment(lines[start].trim()) {
        return None;
    }

    let mut cursor = start;
    let mut fragments = Vec::new();

    while cursor < lines.len() {
        let trimmed = lines[cursor].trim();
        if trimmed.is_empty() {
            cursor += 1;
            continue;
        }
        if !is_short_running_heading_fragment(trimmed) {
            break;
        }
        if let Some((_, body)) = parse_markdown_heading_line(trimmed) {
            let compact = compact_markdown_probe_text(body);
            if !compact.is_empty() {
                fragments.push(compact);
            }
        }
        cursor += 1;
    }

    if fragments.is_empty() {
        return None;
    }

    let compact = fragments.join("");
    (compact.len() >= 4).then_some((cursor, compact))
}

fn has_recent_matching_heading(lines: &[&str], index: usize, compact: &str) -> bool {
    if compact.len() < 4 || index == 0 {
        return false;
    }

    let start = index.saturating_sub(400);
    let mut heading_hits = 0usize;
    for candidate in lines[start..index].iter().rev() {
        let trimmed = candidate.trim();
        if trimmed.is_empty() {
            continue;
        }
        let Some((_, body)) = parse_markdown_heading_line(trimmed) else {
            continue;
        };
        heading_hits += 1;
        if heading_hits > 20 {
            break;
        }

        let candidate_compact = compact_markdown_probe_text(body);
        if candidate_compact.len() < 4 {
            continue;
        }
        if candidate_compact == compact
            || candidate_compact.contains(compact)
            || compact.contains(candidate_compact.as_str())
        {
            return true;
        }
    }

    false
}

fn compact_markdown_probe_text(text: &str) -> String {
    strip_markdown_probe_chars(text)
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase()
}

fn sparse_markdown_fragment_text(line: &str) -> Option<String> {
    short_bold_markdown_fragment_text(line).or_else(|| false_markdown_heading_fragment_text(line))
}

fn short_bold_markdown_fragment_text(line: &str) -> Option<String> {
    let trimmed = line.trim();
    if !trimmed.starts_with("**") || !trimmed.ends_with("**") {
        return None;
    }

    let normalized = normalize_spaces(&strip_markdown_probe_chars(trimmed));
    sparse_fragment_text_is_compactable(&normalized).then_some(normalized)
}

fn false_markdown_heading_fragment_text(line: &str) -> Option<String> {
    let (_, body) = parse_markdown_heading_line(line.trim())?;

    let normalized = normalize_spaces(&strip_markdown_probe_chars(body));
    if !sparse_fragment_text_is_compactable(&normalized) {
        return None;
    }

    let upper = normalized
        .chars()
        .filter(|ch| ch.is_ascii_uppercase())
        .count();
    let alpha = normalized
        .chars()
        .filter(|ch| ch.is_ascii_alphabetic())
        .count();
    let sqlish = normalized.contains("NOT NULL")
        || normalized.contains("DOUBLE PRECISION")
        || normalized.contains("VARCHAR")
        || normalized.contains("CHAR")
        || normalized.contains("INTEGER")
        || normalized.contains("BOOLEAN")
        || normalized.contains("PRIMARY KEY")
        || normalized.contains("FOREIGN KEY");
    let codeish = line_has_hard_code_signal_for_reflow(normalized.as_str())
        || normalized.contains('/')
        || normalized.contains('\\')
        || normalized.contains('_')
        || normalized.contains("::")
        || normalized.contains("->")
        || normalized.contains("//")
        || normalized.ends_with(',')
        || normalized.ends_with(';')
        || normalized.ends_with(')')
        || normalized.ends_with('}');
    let uppercase_heavy = alpha >= 4 && upper * 100 >= alpha * 55;

    (sqlish || codeish || uppercase_heavy).then_some(normalized)
}

fn sparse_fragment_text_is_compactable(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }

    let word_count = trimmed.split_whitespace().count();
    let char_count = trimmed.chars().count();
    (1..=8).contains(&word_count)
        && char_count <= 64
        && !trimmed.chars().any(|ch| matches!(ch, '.' | '!' | '?'))
}

fn merge_plain_markdown_fragments(previous: &str, current: &str) -> Option<String> {
    let previous = previous.trim();
    let current = current.trim();
    if previous.is_empty()
        || current.is_empty()
        || is_markdown_horizontal_rule(previous)
        || is_markdown_horizontal_rule(current)
        || !is_plain_markdown_reflow_candidate(previous)
        || !is_plain_markdown_reflow_candidate(current)
        || plain_markdown_code_fragment_boundary(previous)
        || plain_markdown_code_fragment_boundary(current)
        || plain_markdown_front_matter_label_boundary(current)
    {
        return None;
    }

    let previous_len = previous.chars().count();
    let current_len = current.chars().count();
    if let Some(merged) = merge_split_word_across_markdown_break(previous, current) {
        return Some(merged);
    }
    if previous_len + current_len > 1200 {
        return None;
    }

    let current_starts_continuation = current.chars().next().is_some_and(|ch| {
        ch.is_ascii_lowercase() || matches!(ch, '$' | '#' | '\'' | '"' | ')' | ',')
    });
    let previous_open = previous
        .chars()
        .last()
        .is_some_and(|ch| !matches!(ch, '.' | '!' | '?' | ';' | ':'));
    (previous_open && current_starts_continuation || previous.ends_with(','))
        .then(|| normalize_spaces(&format!("{previous} {current}")))
}

fn plain_markdown_front_matter_label_boundary(line: &str) -> bool {
    let Some((label, _rest)) = split_leading_bold_heading(line.trim()) else {
        return false;
    };
    let normalized = normalize_spaces(&strip_markdown_probe_chars(&label)).to_ascii_lowercase();
    matches!(
        normalized.as_str(),
        "about the book" | "about the author" | "about the authors" | "summary content list"
    )
}

fn plain_markdown_code_fragment_boundary(line: &str) -> bool {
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

fn merge_split_word_across_markdown_break(previous: &str, current: &str) -> Option<String> {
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
    if combined.len() < 4 || fused_alpha_boundary_stopword(combined.as_str()) {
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
    merged.push_str(previous[..split_at].trim_end());
    if !merged.is_empty() && !merged.ends_with(char::is_whitespace) {
        merged.push(' ');
    }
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

fn is_plain_markdown_reflow_candidate(line: &str) -> bool {
    let trimmed = line.trim();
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
        || STRUCT_LIST_RE.is_match(trimmed)
        || line_has_hard_code_signal_for_reflow(trimmed)
        || plain_markdown_code_fragment_boundary(trimmed)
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

fn line_has_hard_code_signal_for_reflow(line: &str) -> bool {
    (CODE_PROMPT_RE.is_match(line) && !prompt_marker_looks_like_plain_prose(line))
        || starts_with_code_keyword(line)
        || line.starts_with("package ")
        || line.starts_with("import ")
        || line.starts_with("func ")
        || line.starts_with("fn ")
        || line.starts_with("let ")
        || line.starts_with("use ")
        || line.starts_with("impl ")
        || line.starts_with("pub ")
        || line.starts_with("def ")
        || line.starts_with("class ")
        || line.contains('{')
        || line.contains('}')
        || line.ends_with(';')
        || line.contains("::")
        || line.contains(":=")
        || line.contains("=>")
        || DOTTED_CALL_RE.is_match(line)
}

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

fn sanitize_c1_control_text(text: &str) -> String {
    if !text.chars().any(|ch| matches!(ch as u32, 0x80..=0x9F)) {
        return text.to_string();
    }

    let mut sanitized = String::with_capacity(text.len());
    for ch in text.chars() {
        if let Some(replacement) = c1_control_text_replacement(ch) {
            sanitized.push_str(replacement);
        } else {
            sanitized.push(ch);
        }
    }
    sanitized
}

fn c1_control_text_replacement(ch: char) -> Option<&'static str> {
    match ch as u32 {
        0x81 => Some(" "),
        0x83 | 0x85 => Some("..."),
        0x84 | 0x97 => Some("\u{2014}"),
        0x96 => Some("\u{2013}"),
        0x8B => Some("<"),
        0x8D | 0x8E | 0x93 | 0x94 => Some("\""),
        0x90..=0x92 => Some("'"),
        0x95 => Some("-"),
        0x9B => Some(">"),
        0x80..=0x9F => Some(" "),
        _ => None,
    }
}

fn unwrap_plain_hard_break_runs(text: &str) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut buf: Vec<String> = Vec::new();
    let mut in_code_fence = false;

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
        if trimmed.starts_with("```") {
            flush(&mut out, &mut buf);
            in_code_fence = !in_code_fence;
            out.push(line.to_string());
            continue;
        }
        if in_code_fence || trimmed.is_empty() || !is_plain_markdown_reflow_candidate(trimmed) {
            flush(&mut out, &mut buf);
            out.push(line.to_string());
            continue;
        }
        buf.push(trimmed.to_string());
    }

    flush(&mut out, &mut buf);
    out.join("\n")
}

pub fn is_footer_noise(text: &str) -> bool {
    let s = text.trim();
    !s.is_empty()
        && (FOOTER_DASH_RE.is_match(s)
            || FOOTER_PAGENUM_RE.is_match(s)
            || FOOTER_PAGE_LABEL_RE.is_match(s))
}

fn split_page_numeral(text: &str) -> (&str, &str) {
    let text = text.trim_end();
    let head = text.trim_end_matches(|ch: char| {
        ch.is_ascii_digit() || matches!(ch, 'i' | 'v' | 'x' | 'l' | 'c')
    });
    (head, &text[head.len()..])
}

fn page_numeral_value(numeral: &str) -> Option<u32> {
    if (1..=4).contains(&numeral.len()) && numeral.bytes().all(|b| b.is_ascii_digit()) {
        return numeral.parse().ok();
    }
    ((1..=7).contains(&numeral.len()) && numeral.bytes().all(|b| b"ivxlc".contains(&b)))
        .then_some(0)
}

fn closes_an_entry(head: &str) -> bool {
    head.ends_with([' ', '.', '\u{2026}', '\u{b7}']) && head.chars().any(char::is_alphabetic)
}

pub fn page_reference(text: &str) -> Option<u32> {
    let (head, numeral) = split_page_numeral(text);
    let value = page_numeral_value(numeral)?;
    (head.trim().is_empty() || closes_an_entry(head)).then_some(value)
}

pub fn ends_with_page_number(text: &str) -> bool {
    let (head, numeral) = split_page_numeral(text);
    page_numeral_value(numeral).is_some() && closes_an_entry(head)
}

pub(crate) fn looks_roman_page_label(text: &str) -> bool {
    let stripped = text.trim_matches(|ch: char| !ch.is_ascii_alphabetic());
    !stripped.is_empty()
        && stripped.len() <= 8
        && stripped.chars().all(|ch| {
            matches!(
                ch.to_ascii_lowercase(),
                'i' | 'v' | 'x' | 'l' | 'c' | 'd' | 'm'
            )
        })
}

#[cfg(test)]
mod tests;
