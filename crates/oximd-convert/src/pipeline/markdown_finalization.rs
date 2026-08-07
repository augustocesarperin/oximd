use std::sync::LazyLock;

use super::*;

static ESCAPED_PTR_IDENT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b([A-Za-z_][A-Za-z0-9_]*)((?:\\\*)+)").expect("valid ptr regex")
});

static CLICK_HERE_CODE_LINK_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\s*(?:\[\s*)?Click here to view code image(?:\s*\]\([^)]*\))?\s*:?\s*")
        .expect("valid click-here regex")
});

static INDD_FURNITURE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\s*\b[a-z]{1,7}[0-9]{0,3}\.indd\b(?:\s+[0-9ivxlcIVXLC]{1,6})?\s*")
        .expect("valid indd regex")
});

static ASM_FUSED_INSTR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)([a-z0-9])(mov|movsxd|movzx|mul|imul|add|sub|push|pop|call|lea|xor|cmp|inc|dec|shl|shr|test|xchg)[ \t]+(r(?:ax|bx|cx|dx|si|di|bp|sp|8|9|1[0-5])|e(?:ax|bx|cx|dx|si|di|bp|sp)|[abcd][xlh]|\[[^\]\n]+\])",
    )
    .expect("valid asm fused regex")
});

static ESCAPED_UNDERSCORE_IDENT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b([A-Za-z][A-Za-z0-9]*)((?:\\_[A-Za-z0-9]+)+)\b").expect("valid us regex")
});

static ESCAPED_LEADING_UNDERSCORE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\\_([A-Za-z][A-Za-z0-9]*(?:\\_[A-Za-z0-9]+)*)").expect("valid lus regex")
});

static ESCAPED_INCLUDE_STMT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"# ?include +\\+<([A-Za-z0-9_/]+\.h)\\+>").expect("valid inc stmt regex")
});

static ESCAPED_INCLUDE_RE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\\+<([A-Za-z0-9_/]+\.h)\\+>").expect("valid include regex"));

pub(super) fn strip_zero_width_noise(markdown: &str) -> String {
    if !markdown.contains('\u{200b}') && !markdown.contains('\u{feff}') {
        return markdown.to_string();
    }
    markdown
        .chars()
        .filter(|&c| c != '\u{200b}' && c != '\u{feff}')
        .collect()
}

pub(super) fn split_fused_assembly_comment_instructions(markdown: &str) -> String {
    if !markdown.contains(';') {
        return markdown.to_string();
    }
    ASM_FUSED_INSTR_RE
        .replace_all(markdown, |caps: &regex::Captures| {
            format!("{}\n{} {}", &caps[1], caps[2].to_lowercase(), &caps[3])
        })
        .into_owned()
}

pub(super) fn apply_format_independent_cleanups(markdown: &str) -> String {
    let mut out = strip_zero_width_noise(markdown);
    out = strip_click_here_code_links(out.as_str());
    out = strip_indd_furniture(out.as_str());
    out = normalize_exotic_bullet_glyphs(out.as_str());
    out = split_fused_assembly_comment_instructions(out.as_str());
    out = render_escaped_identifiers_as_inline_code(out.as_str());
    unescape_markdown_noise_in_code_fences(out.as_str())
}

pub(super) fn strip_click_here_code_links(markdown: &str) -> String {
    if !markdown.contains("Click here to view code") {
        return markdown.to_string();
    }
    let mut out = String::with_capacity(markdown.len());
    for line in markdown.split_inclusive('\n') {
        let cleaned = CLICK_HERE_CODE_LINK_RE.replace_all(line, "");

        if cleaned.trim().is_empty() && line.trim() != cleaned.trim() && !line.trim().is_empty() {
            continue;
        }
        out.push_str(&cleaned);
    }
    out
}

pub(super) fn normalize_exotic_bullet_glyphs(markdown: &str) -> String {
    const GLYPHS: &[char] = &[
        '\u{274d}', '\u{274f}', '\u{2751}', '\u{25aa}', '\u{25b8}', '\u{2023}', '\u{2043}',
        '\u{25d8}',
    ];
    if !GLYPHS.iter().any(|g| markdown.contains(*g)) {
        return markdown.to_string();
    }
    let mut out = String::with_capacity(markdown.len());
    let mut in_fence = false;
    for line in markdown.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_fence = !in_fence;
            out.push_str(line);
            out.push('\n');
            continue;
        }
        if in_fence || !GLYPHS.iter().any(|g| line.contains(*g)) {
            out.push_str(line);
            out.push('\n');
            continue;
        }

        let mut segments: Vec<String> = Vec::new();
        let mut current = String::new();
        for ch in line.chars() {
            if GLYPHS.contains(&ch) {
                segments.push(std::mem::take(&mut current));
            } else {
                current.push(ch);
            }
        }
        segments.push(current);
        let head = segments.remove(0);
        if !head.trim().is_empty() {
            out.push_str(head.trim_end());
            out.push('\n');
        }
        for seg in segments {
            let item = seg.trim();
            if !item.is_empty() {
                out.push_str("- ");
                out.push_str(item);
                out.push('\n');
            }
        }
    }
    out
}

pub(super) fn strip_indd_furniture(markdown: &str) -> String {
    if !markdown.contains(".indd") {
        return markdown.to_string();
    }
    let mut out = String::with_capacity(markdown.len());
    for line in markdown.split_inclusive('\n') {
        let cleaned = INDD_FURNITURE_RE.replace_all(line, " ");
        if cleaned.trim().is_empty() && !line.trim().is_empty() {
            continue;
        }
        out.push_str(cleaned.trim_end_matches([' ', '\t']));
        if line.ends_with('\n') && !cleaned.ends_with('\n') {
            out.push('\n');
        }
    }
    out
}

pub(super) fn render_escaped_identifiers_as_inline_code(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut in_code_fence = false;
    for line in markdown.split_inclusive('\n') {
        let (content, newline) = split_line_ending(line);
        if content.trim_start().starts_with("```") {
            in_code_fence = !in_code_fence;
            out.push_str(content);
            out.push_str(newline);
            continue;
        }

        let trimmed = content.trim_start();
        let is_table_row = trimmed.starts_with('|') && content.matches('|').count() >= 3;
        if (in_code_fence && !is_table_row)
            || !(content.contains("\\*") || content.contains("\\_") || content.contains("\\<"))
        {
            out.push_str(content);
            out.push_str(newline);
            continue;
        }
        let repaired = ESCAPED_PTR_IDENT_RE.replace_all(content, |caps: &regex::Captures| {
            let whole = caps.get(0).expect("match");

            if content[..whole.start()].ends_with("\\*") {
                return whole.as_str().to_string();
            }
            let ident = caps.get(1).map(|m| m.as_str()).unwrap_or_default();
            let stars = caps.get(2).map(|m| m.as_str()).unwrap_or_default();
            format!("`{ident}{}`", stars.replace('\\', ""))
        });
        let repaired =
            ESCAPED_UNDERSCORE_IDENT_RE.replace_all(repaired.as_ref(), |caps: &regex::Captures| {
                let head = caps.get(1).map(|m| m.as_str()).unwrap_or_default();
                let tail = caps.get(2).map(|m| m.as_str()).unwrap_or_default();
                format!("`{head}{}`", tail.replace('\\', ""))
            });
        let repaired = ESCAPED_LEADING_UNDERSCORE_RE
            .replace_all(repaired.as_ref(), |caps: &regex::Captures| {
                let ident = caps.get(1).map(|m| m.as_str()).unwrap_or_default();
                format!("`_{}`", ident.replace('\\', ""))
            })
            .into_owned();
        let repaired = ESCAPED_INCLUDE_STMT_RE
            .replace_all(repaired.as_str(), |caps: &regex::Captures| {
                let header = caps.get(1).map(|m| m.as_str()).unwrap_or_default();
                format!("`#include <{header}>`")
            })
            .into_owned();
        let repaired =
            ESCAPED_INCLUDE_RE.replace_all(repaired.as_str(), |caps: &regex::Captures| {
                let header = caps.get(1).map(|m| m.as_str()).unwrap_or_default();
                format!("`<{header}>`")
            });
        out.push_str(repaired.as_ref());
        out.push_str(newline);
    }
    out
}

pub(super) fn unescape_markdown_noise_in_code_fences(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut in_code_fence = false;
    for line in markdown.split_inclusive('\n') {
        let (content, newline) = split_line_ending(line);
        if content.trim_start().starts_with("```") {
            in_code_fence = !in_code_fence;
            out.push_str(content);
            out.push_str(newline);
            continue;
        }
        if !in_code_fence || !content.contains('\\') {
            out.push_str(content);
            out.push_str(newline);
            continue;
        }
        let mut cleaned = content
            .replace("\\\\\\<", "<")
            .replace("\\\\\\>", ">")
            .replace("\\\\\\{", "{")
            .replace("\\\\\\}", "}")
            .replace("\\<", "<")
            .replace("\\>", ">")
            .replace("\\{", "{")
            .replace("\\}", "}");

        if cleaned.trim_start().starts_with("# include <") {
            cleaned = cleaned.replacen("# include <", "#include <", 1);
        }
        out.push_str(cleaned.as_str());
        out.push_str(newline);
    }
    out
}

pub(super) fn repair_residual_literal_splits_for_structured_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for line in text.split_inclusive('\n') {
        let (content, newline) = split_line_ending(line);
        let repaired = if is_markdown_table_row(content)
            || is_markdown_table_separator(content)
            || !line_has_residual_literal_split(content)
            || residual_literal_split_appears_inside_quotes(content)
        {
            content.to_string()
        } else {
            repair_residual_literal_splits_line(content)
        };
        out.push_str(repaired.as_str());
        out.push_str(newline);
    }
    out
}

pub(super) fn rebuild_structured_line_text_from_spans(
    line: &StructuredLineRecord,
    kind: BlockKind,
) -> Option<String> {
    if line.has_exact_positioned_text() {
        return None;
    }
    if matches!(kind, BlockKind::Code | BlockKind::Table | BlockKind::Math) || line.spans.len() < 2
    {
        return None;
    }
    if line.spans.iter().any(|span| span.is_monospace) {
        return None;
    }

    let rebuilt = join_structured_line_spans_for_text(line.spans.as_slice());
    let rebuilt = normalize_spaces(rebuilt.as_str());
    let current = normalize_spaces(line.text.as_str());
    if rebuilt.is_empty() || rebuilt == current {
        return None;
    }
    if !span_rebuilt_line_preserves_text_sequence(current.as_str(), rebuilt.as_str()) {
        return None;
    }
    if rebuilt.split_whitespace().count() < current.split_whitespace().count() {
        return None;
    }
    if rebuilt
        .chars()
        .filter(|ch| ch.is_ascii_alphabetic())
        .count()
        < 6
    {
        return None;
    }

    Some(rebuilt)
}

fn join_structured_line_spans_for_text(spans: &[StructuredSpanRecord]) -> String {
    let mut out = String::new();
    for span in spans {
        let text = span.text.trim();
        if text.is_empty() {
            continue;
        }
        if out.is_empty() {
            out.push_str(text);
            continue;
        }
        if should_insert_space_between_structured_span_text(out.as_str(), text) {
            out.push(' ');
        }
        out.push_str(text);
    }
    out
}

pub(super) fn should_insert_space_between_structured_span_text(
    previous: &str,
    current: &str,
) -> bool {
    let Some(prev) = previous.chars().rev().find(|ch| !ch.is_whitespace()) else {
        return false;
    };
    let Some(next) = current.chars().find(|ch| !ch.is_whitespace()) else {
        return false;
    };

    if matches!(
        next,
        ',' | '.' | ';' | ':' | '!' | '?' | ')' | ']' | '}' | '\'' | '"' | '`' | '’'
    ) {
        return false;
    }
    if matches!(prev, '(' | '[' | '{' | '\'' | '"' | '`' | '‘') {
        return false;
    }
    true
}

fn span_rebuilt_line_preserves_text_sequence(current: &str, rebuilt: &str) -> bool {
    compact_non_whitespace(current) == compact_non_whitespace(rebuilt)
}

pub(super) fn compact_non_whitespace(text: &str) -> String {
    text.chars().filter(|ch| !ch.is_whitespace()).collect()
}

fn line_has_residual_literal_split(line: &str) -> bool {
    [
        "Y ou",
        "T im",
        "V alasek",
        "Py Charm",
        "i Phone",
        "mac OS",
        "CANV AS",
        "Take a ways",
        "take a ways",
        "Patternmanagement",
        "Repository Patternmanagement",
        "T aken",
        "Pr oject",
    ]
    .iter()
    .any(|marker| line.contains(marker))
}

fn residual_literal_split_appears_inside_quotes(line: &str) -> bool {
    [
        "Y ou",
        "T im",
        "V alasek",
        "Py Charm",
        "i Phone",
        "mac OS",
        "CANV AS",
        "Take a ways",
        "take a ways",
        "Patternmanagement",
        "Repository Patternmanagement",
        "T aken",
        "Pr oject",
    ]
    .iter()
    .any(|marker| {
        line.match_indices(marker)
            .any(|(index, _)| index_is_inside_ascii_quotes(line, index))
    })
}

fn index_is_inside_ascii_quotes(line: &str, target_index: usize) -> bool {
    let mut in_single = false;
    let mut in_double = false;
    let mut escaped = false;

    for (index, ch) in line.char_indices() {
        if index >= target_index {
            break;
        }
        if escaped {
            escaped = false;
            continue;
        }
        if ch == '\\' {
            escaped = true;
            continue;
        }
        match ch {
            '\'' if !in_double => in_single = !in_single,
            '"' if !in_single => in_double = !in_double,
            _ => {}
        }
    }

    in_single || in_double
}

fn repair_residual_literal_splits_line(line: &str) -> String {
    repair_plain_text_for_structured_output_crate(line)
}

pub(super) fn markdown_line_looks_like_code(line: &str) -> bool {
    let trimmed = line.trim();
    let lower = trimmed.to_lowercase();
    let word_count = trimmed.split_whitespace().count();
    lower.starts_with("def ")
        || lower.starts_with("fn ")
        || lower.starts_with("func ")
        || lower.starts_with("class ")
        || lower.starts_with("function ")
        || lower.starts_with("package ")
        || lower.starts_with("import ")
        || lower.starts_with("type ")
        || lower.starts_with("struct ")
        || lower.starts_with("interface ")
        || lower.starts_with("defer ")
        || (lower.starts_with("go func") && trimmed.contains('('))
        || lower.starts_with("let ")
        || lower.starts_with("const ")
        || lower.starts_with("var ")
        || markdown_control_keyword_line_looks_like_code(trimmed, lower.as_str())
        || trimmed.ends_with(';')
        || trimmed.contains("=>")
        || trimmed.contains("->")
        || trimmed.contains(":=")
        || trimmed.contains("::")
        || trimmed.contains('{')
        || trimmed.contains('}')
        || (word_count <= 32 && markdown_line_starts_with_code_call(trimmed))
}

fn markdown_control_keyword_line_looks_like_code(trimmed: &str, lower: &str) -> bool {
    let first = lower.split_whitespace().next().unwrap_or_default();
    if !matches!(
        first,
        "if" | "for" | "while" | "return" | "match" | "switch"
    ) {
        return false;
    }

    let word_count = trimmed.split_whitespace().count();
    let structural = trimmed.contains('{')
        || trimmed.contains('}')
        || trimmed.contains('(')
        || trimmed.contains(')')
        || trimmed.contains(":=")
        || trimmed.contains("==")
        || trimmed.contains("!=")
        || trimmed.contains("&&")
        || trimmed.contains("||")
        || trimmed.ends_with(';');
    if structural {
        return true;
    }

    let sentence_like =
        word_count >= 4 && matches!(trimmed.chars().last(), Some('.' | '!' | '?' | ';' | ':'));
    !sentence_like && word_count <= 5
}

fn markdown_line_starts_with_code_call(trimmed: &str) -> bool {
    let mut saw_identifier = false;
    for ch in trimmed.chars() {
        if ch == '(' {
            return saw_identifier;
        }
        if ch.is_whitespace() {
            return false;
        }
        if ch.is_ascii_alphanumeric() || matches!(ch, '_' | '.') {
            saw_identifier = true;
            continue;
        }
        return false;
    }
    false
}

pub(super) fn split_line_ending(line: &str) -> (&str, &str) {
    if let Some(content) = line.strip_suffix("\r\n") {
        (content, "\r\n")
    } else if let Some(content) = line.strip_suffix('\n') {
        (content, "\n")
    } else {
        (line, "")
    }
}

pub(super) fn is_markdown_table_row(line: &str) -> bool {
    let trimmed = line.trim();
    trimmed.contains('|') && split_markdown_table_cells(trimmed).len() >= 2
}

pub(super) fn is_markdown_table_separator(line: &str) -> bool {
    let cells = split_markdown_table_cells(line);
    let non_empty: Vec<&str> = cells
        .iter()
        .map(|cell| cell.trim())
        .filter(|cell| !cell.is_empty())
        .collect();
    non_empty.len() >= 2
        && non_empty
            .iter()
            .all(|cell| cell.chars().all(|ch| matches!(ch, '-' | ':' | ' ')))
}

pub(super) fn split_markdown_table_cells(row: &str) -> Vec<String> {
    let mut body = row.trim();
    if let Some(stripped) = body.strip_prefix('|') {
        body = stripped;
    }
    if let Some(stripped) = body.strip_suffix('|') {
        body = stripped;
    }

    let mut cells = Vec::new();
    let mut current = String::new();
    let mut escaped = false;
    for ch in body.chars() {
        if ch == '|' && !escaped {
            cells.push(current.trim().to_string());
            current.clear();
        } else {
            current.push(ch);
        }
        escaped = ch == '\\' && !escaped;
        if ch != '\\' {
            escaped = false;
        }
    }
    cells.push(current.trim().to_string());
    cells
}

pub(super) fn markdown_table_cell_looks_numeric_like(cell: &str) -> bool {
    let trimmed = cell.trim();
    if trimmed.is_empty() {
        return false;
    }
    let normalized: String = trimmed
        .chars()
        .filter(|ch| !matches!(*ch, ',' | '%' | '(' | ')' | '[' | ']' | '\\'))
        .collect();
    let normalized = normalized.trim();
    if matches!(normalized, "-" | "—" | "–") {
        return true;
    }
    let mut saw_digit = false;
    for ch in normalized.chars() {
        if ch.is_ascii_digit() {
            saw_digit = true;
        } else if !matches!(ch, '.' | '+' | '-' | ' ') {
            return false;
        }
    }
    saw_digit
}

pub(super) fn cell_has_common_prose_stopword(cell: &str) -> bool {
    cell.split(|ch: char| !ch.is_alphabetic())
        .map(str::to_lowercase)
        .any(|word| is_portuguese_stopword(word.as_str()) || is_english_stopword(word.as_str()))
}

pub(super) fn is_portuguese_stopword(word: &str) -> bool {
    matches!(
        word,
        "a" | "o"
            | "e"
            | "de"
            | "do"
            | "da"
            | "dos"
            | "das"
            | "em"
            | "para"
            | "por"
            | "que"
            | "se"
            | "um"
            | "uma"
            | "os"
            | "as"
            | "com"
            | "como"
            | "ou"
            | "ao"
            | "aos"
            | "no"
            | "na"
            | "nos"
            | "nas"
    )
}

pub(super) fn is_english_stopword(word: &str) -> bool {
    matches!(
        word,
        "a" | "an"
            | "and"
            | "are"
            | "as"
            | "at"
            | "be"
            | "but"
            | "by"
            | "for"
            | "from"
            | "has"
            | "have"
            | "how"
            | "in"
            | "into"
            | "is"
            | "it"
            | "of"
            | "on"
            | "or"
            | "that"
            | "the"
            | "this"
            | "to"
            | "was"
            | "what"
            | "when"
            | "where"
            | "which"
            | "with"
            | "you"
    )
}

#[cfg(test)]
mod asm_split_tests {
    use super::split_fused_assembly_comment_instructions as split;

    #[test]
    fn splits_fused_assembly_instructions() {
        let md = "mul rcx;rax = a * b * c * dmul r8;rax = product";
        let out = split(md);
        assert!(
            out.contains("d\nmul r8"),
            "split before fused mul r8: {out}"
        );
    }

    #[test]
    fn does_not_split_english_words() {
        let md = "Store the address and remove the command from the list.";
        assert_eq!(split(md), md, "English words untouched");
    }

    #[test]
    fn does_not_split_c_for_loop() {
        let md = "for (i = 0; i < n; i++) { total += arr[i]; }";
        assert_eq!(split(md), md, "C semicolons untouched");
    }
}

#[cfg(test)]
mod indd_tests {
    use super::strip_indd_furniture as strip;

    #[test]
    fn removes_indd_stamp_inline() {
        let md = "some text c03.indd 64 more text";
        assert_eq!(strip(md), "some text more text");
    }

    #[test]
    fn drops_indd_only_line() {
        let md = "Real paragraph.\nftoc.indd xiii\nNext paragraph.";
        let out = strip(md);
        assert!(!out.contains(".indd"), "stamp gone: {out}");
        assert!(out.contains("Real paragraph.") && out.contains("Next paragraph."));
    }

    #[test]
    fn keeps_text_without_indd() {
        let md = "No print furniture here, just prose.";
        assert_eq!(strip(md), md);
    }
}

#[cfg(test)]
mod bullet_glyph_tests {
    use super::normalize_exotic_bullet_glyphs as norm;

    #[test]
    fn converts_line_start_glyph_to_bullet() {
        let md = "\u{274d} First item\n\u{274d} Second item";
        let out = norm(md);
        assert!(out.contains("- First item"), "line-start bullet: {out}");
        assert!(!out.contains('\u{274d}'), "glyph gone: {out}");
    }

    #[test]
    fn splits_inline_flattened_list() {
        let md = "Categories: \u{274d} Shopping \u{274d} Social \u{274d} News";
        let out = norm(md);
        assert!(out.contains("Categories:"), "lead-in kept: {out}");
        assert!(out.contains("- Shopping") && out.contains("- Social") && out.contains("- News"));
    }

    #[test]
    fn leaves_plain_text() {
        let md = "No exotic bullets here.";
        assert_eq!(norm(md), md);
    }
}

#[cfg(test)]
mod format_independent_cleanup_tests {
    use super::apply_format_independent_cleanups as clean;

    #[test]
    fn epub_grade_noise_is_removed_by_the_shared_chain() {
        let md = "Intro text.\n\nClick here to view code image\n\n```\nlet x = 1;\n```\n";
        let out = clean(md);
        assert!(
            !out.contains("Click here to view code image"),
            "accessibility boilerplate dropped: {out}"
        );
        assert!(out.contains("Intro text."), "prose kept: {out}");
        assert!(out.contains("let x = 1;"), "code kept: {out}");
    }

    #[test]
    fn shared_chain_normalizes_publisher_bullets_and_stamps() {
        let md = "c03.indd 64\n\n\u{274d} first item\n\u{274d} second item\n";
        let out = clean(md);
        assert!(!out.contains(".indd"), "InDesign stamp dropped: {out}");
        assert!(!out.contains('\u{274d}'), "exotic bullet converted: {out}");
        assert!(out.contains("first item"), "list text kept: {out}");
    }
}
