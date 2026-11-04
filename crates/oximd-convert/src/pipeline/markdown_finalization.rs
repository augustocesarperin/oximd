use std::sync::LazyLock;

use oximd_core::{CodeFences, FenceLine};

use super::*;

static ESCAPED_PTR_IDENT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b([A-Za-z_][A-Za-z0-9_]*)((?:\\\*)+)").expect("valid ptr regex")
});

static CLICK_HERE_CODE_LINK_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\s*(?:\[\s*)?Click here to view code image(?:\s*\]\([^)]*\))?\s*:?\s*")
        .expect("valid click-here regex")
});

static ASM_FUSED_INSTR_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)([a-z0-9])(mov|movsxd|movzx|mul|imul|add|sub|push|pop|call|lea|xor|cmp|inc|dec|shl|shr|test|xchg)[ \t]+((?:r(?:ax|bx|cx|dx|si|di|bp|sp|8|9|1[0-5])|e(?:ax|bx|cx|dx|si|di|bp|sp)|[abcd][xlh])\b|\[[^\]\n]+\])",
    )
    .expect("valid asm fused regex")
});

static ESCAPED_UNDERSCORE_IDENT_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b([A-Za-z][A-Za-z0-9]*)((?:\\_[A-Za-z0-9]+)+)\b").expect("valid us regex")
});

static ESCAPED_LEADING_UNDERSCORE_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:\\_)+[A-Za-z][A-Za-z0-9]*(?:(?:\\_)+[A-Za-z0-9]*)*").expect("valid lus regex")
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
    let mut out = String::with_capacity(markdown.len());
    let mut fences = CodeFences::default();
    for line in markdown.split_inclusive('\n') {
        if fences.classify(line) == FenceLine::Code && line.contains(';') {
            let split = ASM_FUSED_INSTR_RE.replace_all(line, |caps: &regex::Captures| {
                format!("{}\n{} {}", &caps[1], caps[2].to_lowercase(), &caps[3])
            });
            out.push_str(&split);
            continue;
        }
        out.push_str(line);
    }
    out
}

pub(super) fn apply_format_independent_cleanups(markdown: &str) -> String {
    let mut out = strip_zero_width_noise(markdown);
    out = strip_click_here_code_links(out.as_str());
    out = normalize_exotic_bullet_glyphs(out.as_str());
    out = split_fused_assembly_comment_instructions(out.as_str());
    out = render_escaped_identifiers_as_inline_code(out.as_str());
    tighten_spaced_includes_in_code(out.as_str())
}

pub(super) fn clean_markup_prose(blocks: &mut Vec<oximd_markdown::Block>) {
    use oximd_markdown::Block;
    blocks.retain_mut(|block| match block {
        Block::Paragraph(text) | Block::Term(text) | Block::Heading { text, .. } => {
            clean_markup_inline(text);
            !text.trim().is_empty()
        }
        Block::Quote(inner) | Block::Detail(inner) => {
            clean_markup_prose(inner);
            !inner.is_empty()
        }
        Block::List { items, .. } => {
            items.retain_mut(|item| {
                clean_markup_prose(item);
                !item.is_empty()
            });
            !items.is_empty()
        }
        Block::Table(rows) => {
            rows.iter_mut().flatten().for_each(clean_markup_inline);
            true
        }
        Block::Note { text, .. } => {
            clean_markup_inline(text);
            true
        }
        Block::Code { language, text, .. } => {
            if matches!(
                language.as_deref(),
                None | Some("c" | "cpp" | "c++" | "objc")
            ) && text.contains("# include <")
            {
                *text = text
                    .lines()
                    .map(tighten_include)
                    .collect::<Vec<_>>()
                    .join("\n");
            }
            true
        }
        Block::Rule => true,
    });
}

fn clean_markup_inline(text: &mut String) {
    if text.contains("Click here to view code") && !text.contains('`') {
        *text = strip_click_here_code_links(text);
    }
    if !text.contains("\\_") && !text.contains("\\*") {
        return;
    }
    static TICKS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"`+").unwrap());
    let mut out = String::with_capacity(text.len());
    let mut start = 0;
    let mut fence = 0;
    for ticks in TICKS.find_iter(text) {
        if fence == 0 {
            if text[..ticks.start()].ends_with('\\') {
                continue;
            }
            out.push_str(&render_escaped_identifiers_as_inline_code(
                &text[start..ticks.start()],
            ));
            start = ticks.start();
            fence = ticks.len();
        } else if ticks.len() == fence {
            out.push_str(&text[start..ticks.end()]);
            start = ticks.end();
            fence = 0;
        }
    }
    if fence == 0 {
        out.push_str(&render_escaped_identifiers_as_inline_code(&text[start..]));
    } else {
        out.push_str(&text[start..]);
    }
    *text = out;
}

pub(super) fn strip_click_here_code_links(markdown: &str) -> String {
    if !markdown.contains("Click here to view code") {
        return markdown.to_string();
    }
    let mut out = String::with_capacity(markdown.len());
    let mut fences = CodeFences::default();
    for line in markdown.split_inclusive('\n') {
        let (content, newline) = split_line_ending(line);
        if fences.classify(content).is_code() || !CLICK_HERE_CODE_LINK_RE.is_match(content) {
            out.push_str(line);
            continue;
        }
        let cleaned = CLICK_HERE_CODE_LINK_RE.replace_all(content, " ");
        let cleaned = cleaned.trim();
        if cleaned
            .chars()
            .all(|ch| ch.is_whitespace() || matches!(ch, '*' | '#' | '_' | '-'))
        {
            continue;
        }
        out.push_str(cleaned);
        out.push_str(newline);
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
    let mut fences = CodeFences::default();
    for line in markdown.lines() {
        let trimmed = line.trim_start();
        if fences.classify(line).is_code()
            || trimmed.starts_with('|')
            || !line.contains(|ch| splits_into_bullets(ch, trimmed))
        {
            out.push_str(line);
            out.push('\n');
            continue;
        }

        let mut segments: Vec<String> = Vec::new();
        let mut current = String::new();
        for ch in line.chars() {
            if splits_into_bullets(ch, trimmed) {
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

fn splits_into_bullets(ch: char, line: &str) -> bool {
    match ch {
        '\u{25b8}' | '\u{2023}' => line.starts_with(ch),
        _ => matches!(
            ch,
            '\u{274d}' | '\u{274f}' | '\u{2751}' | '\u{25aa}' | '\u{2043}' | '\u{25d8}'
        ),
    }
}

pub(super) fn render_escaped_identifiers_as_inline_code(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut fences = CodeFences::default();
    for line in markdown.split_inclusive('\n') {
        let (content, newline) = split_line_ending(line);
        if fences.classify(content).is_code()
            || !(content.contains("\\*") || content.contains("\\_") || content.contains("\\<"))
        {
            out.push_str(content);
            out.push_str(newline);
            continue;
        }
        let repaired = ESCAPED_PTR_IDENT_RE.replace_all(content, |caps: &regex::Captures| {
            let whole = caps.get(0).expect("match");

            let ident = caps.get(1).map(|m| m.as_str()).unwrap_or_default();
            if content[..whole.start()].ends_with("\\*")
                || !names_a_pointer(ident, &content[whole.end()..])
            {
                return whole.as_str().to_string();
            }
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
                let start = caps.get(0).map_or(0, |whole| whole.start());
                if repaired[..start].ends_with(char::is_alphanumeric) {
                    return caps[0].to_string();
                }
                format!("`{}`", caps[0].replace('\\', ""))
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

fn names_a_pointer(ident: &str, rest: &str) -> bool {
    let mut chars = ident.chars();
    let capitalized_word =
        chars.next().is_some_and(char::is_uppercase) && chars.all(|ch| ch.is_lowercase());
    !capitalized_word
        && rest
            .strip_prefix(' ')
            .and_then(|tail| tail.chars().next())
            .is_some_and(|ch| ch.is_alphabetic() || ch == '_' || ch == '(')
}

fn tighten_include(line: &str) -> String {
    if line.trim_start().starts_with("# include <") {
        line.replacen("# include <", "#include <", 1)
    } else {
        line.to_string()
    }
}

pub(super) fn tighten_spaced_includes_in_code(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut fences = CodeFences::default();
    for line in markdown.split_inclusive('\n') {
        if fences.classify(line) == FenceLine::Code && line.contains("# include <") {
            out.push_str(&tighten_include(line));
        } else {
            out.push_str(line);
        }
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
    let rebuilt = squeeze_spaces(rebuilt.as_str());
    let current = squeeze_spaces(line.text.as_str());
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

fn starts_with_declaration(line: &str) -> bool {
    const KEYWORDS: [&str; 14] = [
        "def",
        "fn",
        "func",
        "function",
        "class",
        "package",
        "import",
        "type",
        "struct",
        "interface",
        "defer",
        "let",
        "const",
        "var",
    ];
    let mut words = line.split_whitespace();
    let (Some(keyword), Some(name)) = (words.next(), words.next()) else {
        return false;
    };
    let after = words.next().unwrap_or_default();
    KEYWORDS.contains(&keyword)
        && name.starts_with(|ch: char| ch.is_ascii_alphabetic() || ch == '_')
        && (name.contains(['(', '{', ':', ';', '<', '.', '='])
            || after.is_empty() && matches!(keyword, "import" | "package")
            || keyword == "type" && matches!(after, "struct" | "interface")
            || after.starts_with(['=', '(', '{', ':', '<']))
}

pub(super) fn markdown_line_looks_like_code(line: &str) -> bool {
    let trimmed = line.trim();
    let lower = trimmed.to_lowercase();
    let word_count = trimmed.split_whitespace().count();
    starts_with_declaration(trimmed)
        || (lower.starts_with("go func") && trimmed.contains('('))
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
        .filter(|word| word.chars().count() > 1)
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
        let md = "```
mul rcx;rax = a * b * c * dmul r8;rax = product
```
";
        let out = split(md);
        assert!(
            out.contains("d\nmul r8"),
            "split before fused mul r8: {out}"
        );
    }

    #[test]
    fn leaves_prose_outside_code_alone() {
        let md = "The latest changes; recall changes.
";
        assert_eq!(split(md), md);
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
    fn code_examples_may_contain_the_publishers_link_text() {
        let code = "````md\n```\nClick here to view code image\n```\n````\n";
        let md = format!("**Click here to view code image**\n{code}");
        assert_eq!(clean(&md), code);
    }

    #[test]
    fn code_keeps_every_backslash() {
        let md = "```sh\ngrep 'a\\{2,3\\}' notes\nsed 's/\\<word\\>/x/'\n```\n";
        assert_eq!(clean(md), md);
    }

    #[test]
    fn shared_chain_normalizes_publisher_bullets() {
        let md = "\u{274d} first item\n\u{274d} second item\n";
        let out = clean(md);
        assert!(!out.contains('\u{274d}'), "exotic bullet converted: {out}");
        assert!(out.contains("first item"), "list text kept: {out}");
    }

    #[test]
    fn an_underscore_inside_a_word_opens_no_code_mark() {
        assert_eq!(clean("| 100\\_i8 | \\_start |"), "| 100\\_i8 | `_start` |");
    }
}
