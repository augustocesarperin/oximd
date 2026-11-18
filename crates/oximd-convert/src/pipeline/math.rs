use std::sync::LazyLock;

use oximd_core::{StructuredBlockRecord, StructuredDocumentRecord};
use oximd_document::detect_math_signal;
use oximd_markdown::code_line_signals;
use rayon::prelude::*;
use regex::Regex;

use super::document_routing::block_looks_like_code_for_routing;
use super::table_processing::looks_table_like_numeric_row;

static ACCOUNTING_REF_FORMULA_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"(?i)(?:^|[A-Za-z ]+)\([A-Z]\)\s*=\s*\([A-Z]\)\(\d+\)(?:\s*[+/-]\s*\([A-Z]\)\(\d+\))+",
    )
    .unwrap()
});

pub(super) fn contains_explicit_latex(text: &str) -> bool {
    has_paired_latex_dollar_delimiters(text)
        || text.contains("\\(")
        || text.contains("\\)")
        || text.contains("\\[")
        || text.contains("\\]")
        || (text.contains("\\begin{") && text.contains('}'))
}

fn has_paired_latex_dollar_delimiters(text: &str) -> bool {
    let mut previous = None;
    for (end, _) in text.match_indices('$') {
        if text[..end].ends_with('\\') {
            continue;
        }
        let Some(start) = previous.replace(end + 1) else {
            continue;
        };
        let inner = &text[start..end];
        if inner.is_empty() {
            return true;
        }
        if !inner.starts_with(|c: char| c.is_whitespace() || c.is_ascii_digit())
            && !inner.ends_with(char::is_whitespace)
            && !text[end + 1..].starts_with(|c: char| c.is_ascii_digit())
        {
            return true;
        }
    }
    false
}

fn has_explicit_math_markers(text: &str) -> bool {
    contains_explicit_latex(text)
        || text.contains('=')
        || text.contains('^')
        || text.contains('∫')
        || text.contains('∑')
        || text.contains('√')
        || text.contains('≤')
        || text.contains('≥')
}

pub(super) fn is_explicit_math_line(text: &str) -> bool {
    if ACCOUNTING_REF_FORMULA_RE.is_match(text.trim()) {
        return false;
    }
    if contains_explicit_latex(text) {
        return true;
    }
    if text.contains('∫')
        || text.contains('∑')
        || text.contains('√')
        || text.contains('≤')
        || text.contains('≥')
    {
        return true;
    }
    has_explicit_math_markers(text) && math_density(text) >= 0.25
}

pub(super) fn math_density(text: &str) -> f64 {
    let mut non_space = 0usize;
    let mut math_chars = 0usize;
    for ch in text.chars() {
        if ch.is_whitespace() {
            continue;
        }
        non_space += 1;
        if ch.is_ascii_digit()
            || matches!(
                ch,
                '=' | '+'
                    | '-'
                    | '*'
                    | '/'
                    | '<'
                    | '>'
                    | '^'
                    | '_'
                    | '('
                    | ')'
                    | '['
                    | ']'
                    | '{'
                    | '}'
                    | '±'
                    | '×'
                    | '÷'
            )
        {
            math_chars += 1;
        }
    }
    if non_space == 0 {
        0.0
    } else {
        math_chars as f64 / non_space as f64
    }
}

fn looks_math_heavy_inline(text: &str) -> bool {
    let trimmed = text.trim();
    !trimmed.is_empty()
        && detect_math_signal(trimmed)
        && (contains_explicit_latex(trimmed) || math_density(trimmed) >= 0.30)
}

fn is_display_candidate(text: &str) -> bool {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return false;
    }
    if trimmed.starts_with("$$") && trimmed.ends_with("$$") {
        return true;
    }
    contains_explicit_latex(trimmed) && math_density(trimmed) >= 0.35 && trimmed.len() <= 120
}

fn is_delimited_display_math(text: &str) -> bool {
    [("$$", "$$"), ("\\[", "\\]")].iter().any(|(open, close)| {
        text.strip_prefix(open)
            .and_then(|rest| rest.strip_suffix(close))
            .is_some_and(|body| !body.trim().is_empty() && !body.contains(open))
    })
}

pub(super) fn superscript_digit(c: char) -> char {
    const DIGITS: [char; 10] = ['⁰', '¹', '²', '³', '⁴', '⁵', '⁶', '⁷', '⁸', '⁹'];
    c.to_digit(10).map_or(c, |d| DIGITS[d as usize])
}

fn closes_arithmetic_group(spans: &[oximd_core::StructuredSpanRecord]) -> bool {
    let mut chars = spans.iter().rev().flat_map(|s| s.text.chars().rev());
    if chars.next() != Some(')') {
        return false;
    }
    let mut operator = false;
    let mut operand = false;
    for c in chars {
        match c {
            '(' => return operator && operand,
            '+' | '−' | '×' | '÷' | '±' if operand => {
                operator = true;
                operand = false;
            }
            c if c.is_alphanumeric() => operand = true,
            c if c.is_whitespace() => {}
            _ => return false,
        }
    }
    false
}

fn preserve_raised_numbers(block: &mut StructuredBlockRecord) {
    let mut updated = false;
    for (line, raw) in block.lines.iter_mut().zip(&mut block.raw_lines) {
        if line.math_kind.is_some() {
            continue;
        }
        let mut changed = false;
        for i in 1..line.spans.len() {
            let base = &line.spans[i - 1];
            let raised = &line.spans[i];
            if base.is_math
                || base.is_monospace
                || raised.is_monospace
                || !super::footnote_links::is_raised_mark(base, raised)
                || (!base.text.as_bytes().last().is_some_and(u8::is_ascii_digit)
                    && !closes_arithmetic_group(&line.spans[..i]))
            {
                continue;
            }
            let number = raised.text.trim_end();
            let digits = number.strip_prefix(['-', '−', '+']).unwrap_or(number);
            if digits.is_empty() || !digits.bytes().all(|b| b.is_ascii_digit()) {
                continue;
            }
            if !changed && !line.has_exact_positioned_text() {
                break;
            }
            line.spans[i].text = raised
                .text
                .chars()
                .map(|c| match c {
                    '−' | '-' => '⁻',
                    '+' => '⁺',
                    _ => superscript_digit(c),
                })
                .collect();
            changed = true;
        }
        if changed {
            line.text = line.spans.iter().map(|s| s.text.as_str()).collect();
            *raw = line.text.trim().to_owned();
            updated = true;
        }
    }
    if updated {
        block.text = block.raw_lines.join("\n");
    }
}

pub(super) fn annotate_math_document_records(
    pages: StructuredDocumentRecord,
) -> StructuredDocumentRecord {
    pages
        .into_par_iter()
        .map(|mut page| {
            super::listings::separate_clauses(&mut page);
            for block in &mut page {
                if block.table_grid.is_some()
                    || block.semantic_role.as_deref() == Some("code")
                    || oximd_markdown::is_email_line(&block.text)
                {
                    continue;
                }
                if is_display_math_block(block) {
                    for line in &mut block.lines {
                        if let Some(tex) = oximd_markdown::display_tex(line) {
                            line.math_kind = Some("display".to_string());
                            line.math_tex = Some(tex);
                        }
                    }
                    continue;
                }
                let set_apart = formulas_set_apart(block);
                for (line, &set_apart) in block.lines.iter_mut().zip(&set_apart) {
                    if let Some(tex) = set_apart
                        .then(|| oximd_markdown::display_tex(line))
                        .flatten()
                    {
                        line.math_kind = Some("display".to_string());
                        line.math_tex = Some(tex);
                    }
                }
                let code_like = block_looks_like_code_for_routing(block);
                if !code_like {
                    preserve_raised_numbers(block);
                }
                for line in block
                    .lines
                    .iter_mut()
                    .filter(|line| line.math_kind.is_none())
                {
                    let raw = line.text.trim();
                    if raw.is_empty() {
                        continue;
                    }
                    let line_mono_ratio = oximd_markdown::line_monospace_ratio(line);
                    let kind = if line_mono_ratio < 0.6 && is_delimited_display_math(raw) {
                        Some("display")
                    } else if code_like {
                        None
                    } else {
                        math_kind_of_line(raw, line_mono_ratio)
                    };
                    if let Some(kind) = kind {
                        line.math_kind = Some(kind.to_string());
                        line.math_tex = Some(raw.to_string());
                    }
                }
            }
            join_numbered_equations(&mut page);
            page
        })
        .collect()
}

fn join_numbered_equations(page: &mut Vec<StructuredBlockRecord>) {
    let mut at = 0;
    let count = page.len();
    while at + 2 < page.len() {
        let Some(tex) = joined_tex(&page[at], &page[at + 1], &page[at + 2]) else {
            at += 1;
            continue;
        };
        let mut tag = page.remove(at + 1);
        let mut below = page.remove(at + 1);
        let above = &mut page[at];
        let line = &mut above.lines[0];
        let tail = &mut below.lines[0];
        line.math_tex = Some(tex);
        line.spans.append(&mut tail.spans);
        if let Some(last) = line.spans.last_mut() {
            last.text.push(' ');
        }
        line.spans.append(&mut tag.lines[0].spans);
        line.text = format!("{}{} {}", line.text, tail.text, tag.text);
        above.raw_lines = vec![line.text.clone()];
        above.text = line.text.clone();
        above.bbox = [above.bbox, tag.bbox, below.bbox]
            .into_iter()
            .flatten()
            .reduce(oximd_core::bbox_union);
        at += 1;
    }
    if count != page.len() {
        for (i, block) in page.iter_mut().enumerate() {
            block.index = i;
        }
    }
}

fn joined_tex(
    a: &StructuredBlockRecord,
    tag: &StructuredBlockRecord,
    b: &StructuredBlockRecord,
) -> Option<String> {
    let number = tag.text.trim();
    if !is_formula_number(number)
        || [a, tag, b].iter().any(|part| {
            part.lines.len() != 1
                || part.table_grid.is_some()
                || part.semantic_role.is_some()
                || part.lines[0].text != part.text
        })
    {
        return None;
    }
    let (top, mark, bottom) = (a.bbox?, tag.bbox?, b.bbox?);
    let size = a.line_sizes.first().copied()?;
    let gap = mark.0 - top.2.max(bottom.2);
    if !(gap > 0.
        && gap < size * 14.
        && top.3 < mark.3
        && mark.3 < bottom.3
        && bottom.3 - top.3 <= 2.2 * size
        && bottom.0 < top.2
        && bottom.2 > top.0)
    {
        return None;
    }
    let mut depth = 0;
    let mut tex = String::new();
    for (i, part) in [a, b].iter().enumerate() {
        let line = &part.lines[0];
        let body = line.math_tex.as_deref()?;
        if line.math_kind.as_deref() != Some("display") || body.contains("\\tag") {
            return None;
        }
        for ch in part.text.chars() {
            match ch {
                '(' => depth += 1,
                ')' => depth -= 1,
                _ => {}
            }
            if depth < 0 {
                return None;
            }
        }
        if i == 0 && depth == 0 {
            return None;
        }
        tex.push_str(body);
    }
    (depth == 0).then(|| format!("{tex}\\tag{{{}}}", &number[1..number.len() - 1]))
}

fn is_display_math_block(block: &StructuredBlockRecord) -> bool {
    if !(1..=DISPLAY_MAX_LINES + 1).contains(&block.lines.len()) {
        return false;
    }
    let rows = block
        .lines
        .iter()
        .filter(|line| !is_formula_number(line.text.trim()));
    let count = rows.clone().count();
    if count == 0 || count > DISPLAY_MAX_LINES {
        return false;
    }
    let (math, all) = rows
        .map(oximd_markdown::math_share)
        .fold((0, 0), |(math, all), (m, a)| (math + m, all + a));
    all >= DISPLAY_MIN_CHARS && math as f64 >= all as f64 * DISPLAY_MIN_MATH_SHARE
}

fn formulas_set_apart(block: &StructuredBlockRecord) -> Vec<bool> {
    let extents: Vec<Option<(f64, f64)>> = block
        .lines
        .iter()
        .map(|line| {
            let boxes = line.spans.iter().filter_map(|span| span.bbox);
            boxes
                .map(|bbox| (bbox.0, bbox.2))
                .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)))
        })
        .collect();
    let text = extents
        .iter()
        .flatten()
        .copied()
        .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
    block
        .lines
        .iter()
        .zip(extents)
        .map(|(line, extent)| {
            let (Some((left, right)), Some((start, end))) = (text, extent) else {
                return false;
            };
            let size = line.spans.iter().map(|span| span.size).fold(0.0, f64::max);
            let mut words = line.text.split_whitespace();
            let opens = words.next().filter(|word| is_formula_number(word));
            let closes = words.next_back().filter(|word| is_formula_number(word));
            let number = opens.or(closes).map_or(0, |word| word.chars().count());
            let (math, all) = oximd_markdown::math_share(line);
            let all = all.saturating_sub(number);
            if line.text.contains('⁄')
                && line.text.contains('=')
                && math >= all
                && all >= DISPLAY_MIN_CHARS
            {
                return true;
            }
            all >= DISPLAY_MIN_CHARS
                && math as f64 >= all as f64 * DISPLAY_MIN_MATH_SHARE
                && (opens.is_some() || start - left >= size)
                && (closes.is_some() || right - end >= size)
        })
        .collect()
}

fn is_formula_number(word: &str) -> bool {
    word.strip_prefix('(')
        .and_then(|rest| rest.strip_suffix(')'))
        .is_some_and(|number| {
            number.len() <= MAX_FORMULA_NUMBER
                && number.contains(|ch: char| ch.is_ascii_digit())
                && number
                    .chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-'))
        })
}

const MAX_FORMULA_NUMBER: usize = 7;
const DISPLAY_MAX_LINES: usize = 3;
const DISPLAY_MIN_CHARS: usize = 4;
const DISPLAY_MIN_MATH_SHARE: f64 = 0.6;

fn math_kind_of_line(raw: &str, line_mono_ratio: f64) -> Option<&'static str> {
    let code = code_line_signals(raw, line_mono_ratio);
    if code.is_code || code.is_strong || looks_table_like_numeric_row(raw) {
        None
    } else if is_display_candidate(raw) {
        Some("display")
    } else if contains_explicit_latex(raw) || looks_math_heavy_inline(raw) {
        Some("inline")
    } else {
        None
    }
}

#[cfg(test)]
mod dollar_tests {
    use super::contains_explicit_latex;

    #[test]
    fn mathematical_steps_do_not_turn_an_explicit_listing_into_an_equation() {
        use oximd_core::{StructuredBlockRecord, StructuredLineRecord};
        let mut block = StructuredBlockRecord {
            semantic_role: Some("code".into()),
            ..Default::default()
        };
        for text in [
            "1: procedure",
            "2:   if g[w_i] < p_i then",
            "$$x = y$$",
            "3: end",
        ] {
            block.lines.push(StructuredLineRecord {
                text: text.into(),
                ..Default::default()
            });
            block.raw_lines.push(text.into());
            block.line_sizes.push(10.);
        }
        block.text = block.raw_lines.join("\n");
        let pages = super::annotate_math_document_records(vec![vec![block.clone()]]);
        assert_eq!(pages[0][0], block);
    }

    #[test]
    fn the_tag_between_halves_of_an_equation_goes_after_it() {
        use oximd_core::{StructuredBlockRecord, StructuredLineRecord, StructuredSpanRecord};
        let line = |text: &str, x: f64, y: f64, math: bool| {
            let bbox = (x, y, x + text.len() as f64 * 5., y + 10.);
            StructuredBlockRecord {
                text: text.into(),
                bbox: Some(bbox),
                raw_lines: vec![text.into()],
                line_sizes: vec![10.],
                lines: vec![StructuredLineRecord {
                    text: text.into(),
                    spans: vec![StructuredSpanRecord {
                        text: text.into(),
                        bbox: Some(bbox),
                        size: 10.,
                        is_math: math,
                        ..Default::default()
                    }],
                    ..Default::default()
                }],
                ..Default::default()
            }
        };
        let pages = super::annotate_math_document_records(vec![
            vec![
                line("x = f(a,", 50., 30., true),
                line("(4)", 180., 37., false),
                line("b + c)", 70., 44., true),
            ],
            vec![
                line("x = a", 50., 30., true),
                line("(5)", 180., 37., false),
                line("y = b", 70., 44., true),
            ],
        ]);
        assert_eq!(pages[0].len(), 1);
        let joined = &pages[0][0];
        assert!(joined.lines_in_step());
        assert!(joined.lines[0].has_exact_positioned_text());
        assert_eq!(
            joined.lines[0].math_tex.as_deref(),
            Some("x=f(a,b+c)\\tag{4}")
        );
        assert_eq!(pages[1].len(), 3);
    }

    #[test]
    fn an_equation_tag_is_not_a_fourth_row() {
        use oximd_core::{StructuredBlockRecord, StructuredLineRecord, StructuredSpanRecord};
        let mut block = StructuredBlockRecord {
            lines: ["=a⁄b", "(A.6)", "=2x", "=y"]
                .map(|s| StructuredLineRecord {
                    text: s.into(),
                    spans: vec![StructuredSpanRecord {
                        text: s.into(),
                        is_math: !s.starts_with('('),
                        ..Default::default()
                    }],
                    ..Default::default()
                })
                .into(),
            ..Default::default()
        };
        assert!(super::is_display_math_block(&block));
        block.lines[1] = block.lines[0].clone();
        assert!(!super::is_display_math_block(&block));
    }

    #[test]
    fn prices_and_shell_variables_are_not_math() {
        assert!(!contains_explicit_latex(
            "Prices rose from $5 to $10 last year"
        ));
        assert!(!contains_explicit_latex("Set $PATH and $HOME first"));
        assert!(contains_explicit_latex("where $x^2$ grows"));
        assert!(contains_explicit_latex("$$a + b$$"));
    }

    #[test]
    fn only_a_whole_line_between_display_delimiters_is_display_math() {
        use super::is_delimited_display_math;
        assert!(is_delimited_display_math("$$\\int_0^1 f(x) \\, dx$$"));
        assert!(is_delimited_display_math("\\[ a^2 + b^2 \\]"));
        assert!(!is_delimited_display_math("$$"));
        assert!(!is_delimited_display_math("echo $$"));
        assert!(!is_delimited_display_math("$$a$$ and $$b$$"));
    }
}
