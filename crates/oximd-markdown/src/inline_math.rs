use oximd_core::{
    SCRIPT_MAX_SIZE_RATIO, StructuredLineRecord, StructuredSpanRecord, escaped_text, raised_digit,
    tex_of_text, with_plain_fractions,
};

const SCRIPT_RAISE_MIN_EM: f64 = 0.2;
const SCRIPT_DROP_MIN_EM: f64 = 0.1;
const MARKS: &[char] = &['•', '∗', '†', '‡', '§', '¶', '◦', '·', '∙'];
const PLAIN_SIGNS: &[char] = &['−', '–', '—', '‘', '’', '“', '”', '′', '″', '…'];
const DELIMITERS: &[char] = &['⟨', '⟩', '(', ')', '[', ']', '|', '‖', '∥', '/'];
const OPERATORS: &str = "0123456789=+-−()[]{},.:;/<>|!'*·×÷";
const RELATIONS: &[char] = &[
    '=', '<', '>', '≤', '≥', '≠', '≈', '∼', '≡', '∈', '∉', '→', '+', '-', '−', '×', '·', '⋅',
];
const QUANTITY_PREFIXES: &[char] = &['<', '>', '≤', '≥', '≈', '∼', '×'];

#[derive(Clone, Copy, PartialEq)]
enum Role {
    Math,
    Raised,
    Lowered,
    Operator,
    Text,
}

pub(crate) fn with_inline_math(line: &StructuredLineRecord) -> Option<StructuredLineRecord> {
    if !line.spans.iter().any(|span| span.is_math) {
        return None;
    }
    let source = with_compared_numbers(&line.spans);
    let mut base = main_baseline(&source);
    let mut roles: Vec<Role> = source
        .iter()
        .map(|span| {
            let current = role(span, base);
            if current == Role::Math
                && span.text.contains(char::is_alphanumeric)
                && let Some(bbox) = span.bbox
            {
                base = Some((span.size, bbox.3));
            }
            current
        })
        .collect();
    group_fenced_variables(&source, &mut roles);
    let mut spans: Vec<StructuredSpanRecord> = Vec::with_capacity(source.len());
    let mut index = 0;
    let mut formulas = 0;
    while index < source.len() {
        if roles[index] != Role::Math {
            spans.push(source[index].clone());
            index += 1;
            continue;
        }
        let end = closing_brackets(&source, &roles, index, formula_end(&source, &roles, index));
        let run = &source[index..end];
        if !run
            .iter()
            .flat_map(|span| span.text.chars())
            .any(has_substance)
        {
            spans.extend(run.iter().cloned());
        } else {
            spans.extend(formula_spans(run, &roles[index..end]));
            formulas += 1;
        }
        index = end;
    }
    (formulas > 0).then(|| StructuredLineRecord {
        text: spans.iter().map(|span| span.text.as_str()).collect(),
        spans,
        ..line.clone()
    })
}

fn group_fenced_variables(spans: &[StructuredSpanRecord], roles: &mut [Role]) {
    let mut open = None;
    let mut norm = None;
    for (i, span) in spans.iter().enumerate() {
        if roles[i] != Role::Math {
            continue;
        }
        let start = match span.text.trim() {
            "⟨" => {
                open = Some(i);
                continue;
            }
            "⟩" => {
                let Some(start) = open.take() else { continue };
                if !spans[start..i].iter().any(|s| s.text.trim() == "|") {
                    continue;
                }
                start
            }
            "∥" | "‖" => {
                let Some(start) = norm.take() else {
                    norm = Some(i);
                    continue;
                };
                start
            }
            _ => continue,
        };
        let parts = &mut roles[start..=i];
        let variables = parts.iter().zip(&spans[start..=i]).all(|(role, s)| {
            let mut chars = s.text.trim().chars();
            *role != Role::Text
                || chars.next().is_some_and(char::is_alphabetic) && chars.next().is_none()
        });
        if !variables && span.text.trim() != "⟩" {
            continue;
        }
        for part in parts {
            if !variables {
                *part = Role::Text;
            } else if *part == Role::Text {
                *part = Role::Math;
            }
        }
    }
}

fn with_compared_numbers(spans: &[StructuredSpanRecord]) -> Vec<StructuredSpanRecord> {
    let mut out: Vec<StructuredSpanRecord> = Vec::with_capacity(spans.len() + 2);
    let mut number_open = false;
    for span in spans {
        let continues = number_open && span.text.starts_with(|ch: char| ch.is_ascii_digit());
        number_open = false;
        let cut = leading_number(&span.text)
            .filter(|_| !span.is_math && (continues || expects_number(&out)));
        match cut {
            Some(cut) => {
                let (number, rest) = span.text.split_at(cut);
                let share = number.chars().count() as f64 / span.text.chars().count() as f64;
                let split_x = span.bbox.map(|(x0, _, x1, _)| x0 + (x1 - x0) * share);
                out.push(StructuredSpanRecord {
                    text: number.to_string(),
                    is_math: true,
                    bbox: span
                        .bbox
                        .zip(split_x)
                        .map(|((x0, y0, _, y1), x)| (x0, y0, x, y1)),
                    ..span.clone()
                });
                if rest.is_empty() {
                    number_open = true;
                } else {
                    out.push(StructuredSpanRecord {
                        text: rest.to_string(),
                        bbox: span
                            .bbox
                            .zip(split_x)
                            .map(|((_, y0, x1, y1), x)| (x, y0, x1, y1)),
                        ..span.clone()
                    });
                }
            }
            None => out.push(span.clone()),
        }
    }
    out
}

fn expects_number(spans: &[StructuredSpanRecord]) -> bool {
    let ends_in_a_script = |span: &StructuredSpanRecord| {
        let tex = span.tex.as_deref().unwrap_or_default();
        tex.trim_end().ends_with('}')
    };
    if spans.last().is_some_and(ends_in_a_script) {
        return false;
    }
    let formula: Vec<&str> = spans
        .iter()
        .rev()
        .take_while(|span| span.is_math)
        .map(|span| span.text.as_str())
        .collect();
    let formula: String = formula.into_iter().rev().collect();
    let formula = formula.trim_end();
    formula.strip_suffix(RELATIONS).is_some_and(|operand| {
        formula.ends_with(QUANTITY_PREFIXES) || operand.chars().any(char::is_alphanumeric)
    })
}

fn leading_number(text: &str) -> Option<usize> {
    let start = text.len() - text.trim_start().len();
    let rest = &text[start..];
    let run = rest
        .find(|ch: char| !(ch.is_ascii_digit() || ch == '.' || ch == ','))
        .unwrap_or(rest.len());
    let number = rest[..run].trim_end_matches(['.', ',']);
    if !number.starts_with(|ch: char| ch.is_ascii_digit()) {
        return None;
    }
    let end = start + number.len();
    (!text[end..].starts_with(char::is_alphanumeric)).then_some(end)
}

fn has_substance(ch: char) -> bool {
    ch.is_alphanumeric()
        || (!ch.is_ascii()
            && ![DELIMITERS, MARKS, PLAIN_SIGNS]
                .iter()
                .any(|signs| signs.contains(&ch)))
}

fn main_baseline(spans: &[StructuredSpanRecord]) -> Option<(f64, f64)> {
    let main = spans
        .iter()
        .filter(|s| s.bbox.is_some() && s.text.contains(char::is_alphanumeric))
        .max_by(|a, b| {
            a.size
                .total_cmp(&b.size)
                .then(a.text.len().cmp(&b.text.len()))
        })
        .or_else(|| {
            spans
                .iter()
                .find(|s| s.bbox.is_some() && !s.text.trim().is_empty())
        })?;
    main.bbox.map(|bbox| (main.size, bbox.3))
}

fn role(span: &StructuredSpanRecord, base: Option<(f64, f64)>) -> Role {
    if span.tex.is_some() {
        return Role::Math;
    }
    let text = span.text.trim();
    if let (Some((size, baseline)), Some(bbox)) = (base, span.bbox)
        && !text.is_empty()
        && span.size <= size * SCRIPT_MAX_SIZE_RATIO
    {
        if bbox.3 <= baseline - size * SCRIPT_RAISE_MIN_EM {
            return Role::Raised;
        }
        if bbox.3 >= baseline + size * SCRIPT_DROP_MIN_EM {
            return Role::Lowered;
        }
    }
    if span.is_math && !text.is_empty() && !text.chars().all(|ch| MARKS.contains(&ch)) {
        Role::Math
    } else if !span.is_math
        && span
            .text
            .chars()
            .all(|ch| ch.is_whitespace() || OPERATORS.contains(ch))
    {
        Role::Operator
    } else {
        Role::Text
    }
}

fn formula_end(spans: &[StructuredSpanRecord], roles: &[Role], start: usize) -> usize {
    let mut end = start + 1;
    loop {
        while end < roles.len()
            && (roles[end] == Role::Math
                || matches!(roles[end], Role::Raised | Role::Lowered)
                    && spans[end - 1].tex.is_none())
        {
            end += 1;
        }
        let mut next = end;
        while next < roles.len() && roles[next] == Role::Operator {
            next += 1;
        }
        if next > end && next < roles.len() && roles[next] == Role::Math {
            end = next;
        } else {
            return end;
        }
    }
}

fn closing_brackets(
    spans: &[StructuredSpanRecord],
    roles: &[Role],
    start: usize,
    end: usize,
) -> usize {
    let balance_of = |text: &str| -> i32 {
        text.chars()
            .map(|ch| match ch {
                '(' | '[' => 1,
                ')' | ']' => -1,
                _ => 0,
            })
            .sum()
    };
    let mut balance: i32 = spans[start..end]
        .iter()
        .map(|span| balance_of(&span.text))
        .sum();
    let opens_after = spans
        .get(end)
        .is_some_and(|span| span.text.trim_start().starts_with(['(', '[']));
    if balance <= 0 && !opens_after {
        return end;
    }
    for next in end..spans.len() {
        if roles[next] != Role::Operator {
            break;
        }
        balance += balance_of(&spans[next].text);
        if balance <= 0 {
            return next + 1;
        }
    }
    end
}

pub fn math_share(line: &StructuredLineRecord) -> (usize, usize) {
    let visible =
        |span: &StructuredSpanRecord| span.text.chars().filter(|ch| !ch.is_whitespace()).count();
    let all = line.spans.iter().map(visible).sum();
    if !line.spans.iter().any(|span| span.is_math) {
        return (0, all);
    }
    let base = main_baseline(&line.spans);
    let math = line
        .spans
        .iter()
        .filter(|span| role(span, base) != Role::Text)
        .map(visible)
        .sum();
    (math, all)
}

pub fn display_tex(line: &StructuredLineRecord) -> Option<String> {
    if !line.spans.iter().any(|span| span.is_math) {
        return None;
    }
    let base = main_baseline(&line.spans);
    let roles: Vec<Role> = line.spans.iter().map(|span| role(span, base)).collect();
    if line.text.contains('⁄')
        && line.spans.iter().all(|span| span.tex.is_none())
        && (0..roles.len()).any(|start| words_from(&line.spans, &roles, start).is_some())
    {
        return None;
    }
    Some(compact_tex(&tagged(formula_body(&line.spans, &roles))))
}

pub fn opens_with_words(line: &StructuredLineRecord) -> bool {
    let base = main_baseline(&line.spans);
    let roles: Vec<Role> = line.spans.iter().map(|span| role(span, base)).collect();
    let text: String = line
        .spans
        .iter()
        .zip(&roles)
        .take_while(|(span, role)| {
            matches!(role, Role::Text | Role::Operator) && !span.is_math && !is_named_operator(span)
        })
        .map(|(span, _)| span.text.as_str())
        .collect();
    let words = text.trim_start();
    if text == line.text {
        holds_a_word(words)
    } else {
        words
            .rsplit_once(char::is_whitespace)
            .is_some_and(|(before, _)| holds_a_word(before))
    }
}

fn words_from(
    spans: &[StructuredSpanRecord],
    roles: &[Role],
    start: usize,
) -> Option<(usize, String)> {
    let length = spans[start..]
        .iter()
        .zip(&roles[start..])
        .take_while(|(span, role)| {
            (**role == Role::Text || span.text.trim().is_empty())
                && !span.is_math
                && !is_named_operator(span)
                && !is_a_styled_letter(span)
        })
        .count();
    let words: String = spans[start..start + length]
        .iter()
        .map(|span| span.text.as_str())
        .collect();
    holds_a_word(&words).then_some((start + length, words))
}

fn holds_a_word(text: &str) -> bool {
    text.split(|ch: char| !ch.is_alphabetic())
        .any(|word| word.chars().nth(1).is_some())
}

fn is_named_operator(span: &StructuredSpanRecord) -> bool {
    !span.italic
        && matches!(
            span.text.trim(),
            "ln" | "log" | "exp" | "sin" | "cos" | "tan" | "sinh" | "cosh" | "tanh"
        )
}

fn is_a_styled_letter(span: &StructuredSpanRecord) -> bool {
    let mut letters = span.text.trim().chars();
    (span.bold || span.italic)
        && letters.next().is_some_and(char::is_alphabetic)
        && letters.next().is_none()
}

pub(crate) const WORDS_OPEN: [&str; 3] = ["\\text{", "\\textit{", "\\textbf{"];

fn style_of(spans: &[StructuredSpanRecord]) -> &'static str {
    let mut written = spans
        .iter()
        .filter(|span| span.text.contains(char::is_alphabetic));
    if written.clone().all(|span| span.bold) {
        WORDS_OPEN[2]
    } else if written.all(|span| span.italic) {
        WORDS_OPEN[1]
    } else {
        WORDS_OPEN[0]
    }
}

fn compact_tex(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut rest = body;
    while let Some((at, open)) = WORDS_OPEN
        .iter()
        .filter_map(|open| rest.find(open).map(|at| (at, *open)))
        .min()
    {
        let after = &rest[at + open.len()..];
        let end = end_of_group(after);
        push_compact(&mut out, &rest[..at]);
        out.push_str(open);
        out.push_str(&after[..end]);
        rest = &after[end..];
    }
    push_compact(&mut out, rest);
    out
}

fn end_of_group(tex: &str) -> usize {
    let mut depth = 1;
    let mut escaped = false;
    for (at, ch) in tex.char_indices() {
        match ch {
            _ if escaped => escaped = false,
            '\\' => escaped = true,
            '{' => depth += 1,
            '}' => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return at + 1;
        }
    }
    tex.len()
}

fn push_compact(out: &mut String, body: &str) {
    let mut spaced = false;
    for ch in body.chars() {
        if ch.is_whitespace() {
            if ends_with_lone_backslash(out) {
                out.push(' ');
            }
            spaced = !out.is_empty();
            continue;
        }
        if spaced && keeps_space_before(out, ch) {
            out.push(' ');
        }
        spaced = false;
        out.push(ch);
    }
}

fn ends_with_lone_backslash(tex: &str) -> bool {
    let before = tex.trim_end_matches('\\');
    (tex.len() - before.len()) % 2 == 1
}

fn keeps_space_before(tex: &str, next: char) -> bool {
    if ends_with_command(tex) {
        return next.is_alphabetic();
    }
    tex.chars().next_back().is_some_and(char::is_alphanumeric) && next.is_alphanumeric()
}

fn ends_with_command(tex: &str) -> bool {
    let name = tex.trim_end_matches(|ch: char| ch.is_ascii_alphabetic());
    name.len() < tex.len() && name.ends_with('\\')
}

fn tagged(body: String) -> String {
    let Some(open) = body.rfind(" (") else {
        return body;
    };
    match body[open + 2..].strip_suffix(')') {
        Some(number) if is_an_equation_number(number) => {
            let formula = body[..open]
                .trim_end()
                .trim_end_matches(['.', ',', ';', ':']);
            format!("{formula} \\tag{{{number}}}")
        }
        _ => body,
    }
}

fn is_an_equation_number(text: &str) -> bool {
    let letters = text.chars().filter(char::is_ascii_alphabetic).count();
    text.contains(|ch: char| ch.is_ascii_digit())
        && letters <= 1
        && text
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-'))
}

fn formula_body(spans: &[StructuredSpanRecord], roles: &[Role]) -> String {
    let mut body = String::new();
    let mut index = 0;
    while index < spans.len() {
        if !matches!(roles[index], Role::Raised | Role::Lowered) {
            let span = &spans[index];
            if let Some(tex) = &span.tex {
                body.push_str(tex);
                body.push(' ');
            } else if let Some(tex) = fraction_tex(span) {
                body.push_str(&tex);
            } else if is_named_operator(span) {
                body.push('\\');
                body.push_str(span.text.trim());
                body.push(' ');
            } else if let Some((end, words)) = words_from(spans, roles, index) {
                let space = if index > 0
                    && (words.starts_with(char::is_whitespace) || follows_a_space(spans, index))
                {
                    " "
                } else {
                    ""
                };
                let words = if end == spans.len() {
                    words.trim()
                } else {
                    words.trim_start()
                };
                let style = style_of(&spans[index..end]);
                push_words(&mut body, &format!("{space}{words}"), style);
                index = end;
                continue;
            } else if span.bold && is_a_styled_letter(span) {
                body.push_str(&format!("\\mathbf{{{}}}", tex_of_text(span.text.trim())));
            } else {
                body.push_str(&tex_of_text(&span.text));
            }
            index += 1;
            continue;
        }
        let start = index;
        while index < spans.len()
            && (matches!(roles[index], Role::Raised | Role::Lowered)
                || spans[index].text.trim().is_empty())
        {
            index += 1;
        }
        body.truncate(body.trim_end().len());
        for level in [Role::Lowered, Role::Raised] {
            let script = (start..index)
                .filter(|&i| roles[i] == level)
                .map(|i| &spans[i]);
            write_script(&mut body, level, script);
        }
    }
    body.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn follows_a_space(spans: &[StructuredSpanRecord], index: usize) -> bool {
    let before = index.checked_sub(1).and_then(|before| spans[before].bbox);
    before
        .zip(spans[index].bbox)
        .is_some_and(|(before, own)| own.0 - before.2 >= WORD_SPACE_EM * spans[index].size)
}

const WORD_SPACE_EM: f64 = 0.2;

fn push_words(body: &mut String, text: &str, style: &str) {
    let is_word = |word: &&str| word.chars().nth(1).is_some();
    let place = |word: &str| word.as_ptr() as usize - text.as_ptr() as usize;
    let words = || text.split(|ch: char| !ch.is_alphabetic()).filter(is_word);
    let (Some(first), Some(last)) = (words().next(), words().next_back()) else {
        return;
    };
    let before = &text[..place(first)];
    let phrase = &text[place(first)..place(last) + last.len()];
    let after = &text[place(last) + last.len()..];
    if FUNCTION_NAMES.contains(&phrase) {
        body.push_str(&tex_of_text(before));
        body.push_str(&format!("\\{phrase} "));
        body.push_str(&tex_of_text(after));
        return;
    }
    let signs = before.trim_end();
    let spaces = after.len() - after.trim_start().len();
    body.push_str(&tex_of_text(signs));
    body.push_str(style);
    body.push_str(&before[signs.len()..]);
    body.push_str(&escaped_text(phrase));
    body.push_str(&after[..spaces]);
    body.push('}');
    body.push_str(&tex_of_text(&after[spaces..]));
}

const FUNCTION_NAMES: [&str; 32] = [
    "arccos", "arcsin", "arctan", "arg", "cos", "cosh", "cot", "coth", "csc", "deg", "det", "dim",
    "exp", "gcd", "hom", "inf", "ker", "lg", "lim", "liminf", "limsup", "ln", "log", "max", "min",
    "Pr", "sec", "sin", "sinh", "sup", "tan", "tanh",
];

fn fraction_tex(span: &StructuredSpanRecord) -> Option<String> {
    if !span.is_math {
        return None;
    }
    let text = span.text.trim();
    let (a, b) = text.split_once('⁄')?;
    let atom = |s: &str| {
        let digits = |t: &str| !t.is_empty() && t.bytes().all(|b| b.is_ascii_digit());
        !s.is_empty() && s.chars().all(|c| c.is_alphanumeric() || c == '∂')
            || s.split_once('.')
                .is_some_and(|(a, b)| digits(a) && digits(b))
    };
    if atom(a) && atom(b) {
        return Some(format!(
            "\\frac{{{}}}{{{}}}",
            tex_of_text(a),
            tex_of_text(b)
        ));
    }
    let (top, bottom) = text
        .strip_prefix('(')?
        .strip_suffix(')')?
        .split_once(")⁄(")?;
    let group = |mut raw: &str| -> Option<String> {
        let mut result = String::new();
        while let Some((before, after)) = raw.split_once('⁄') {
            let (prefix, a) = before.rsplit_once('(')?;
            let (b, tail) = after.split_once(')')?;
            if !atom(a) || !atom(b) {
                return None;
            }
            fraction_scripts(prefix, &mut result)?;
            result.push_str(&format!(
                "\\frac{{{}}}{{{}}}",
                tex_of_text(a),
                tex_of_text(b)
            ));
            raw = tail;
        }
        fraction_scripts(raw, &mut result)?;
        (!result.is_empty()).then_some(result)
    };
    Some(format!("\\frac{{{}}}{{{}}}", group(top)?, group(bottom)?))
}

fn fraction_scripts(mut raw: &str, out: &mut String) -> Option<()> {
    while let Some(i) = raw.find(['^', '_']) {
        out.push_str(&tex_of_text(&raw[..i]));
        let rest = &raw[i + 1..];
        let (script, tail) = if let Some(group) = rest.strip_prefix('{') {
            group.split_once('}')?
        } else if rest.starts_with('(') {
            rest.split_at(rest.find(')')? + 1)
        } else {
            return None;
        };
        out.push(raw.as_bytes()[i] as char);
        out.push('{');
        out.push_str(&tex_of_text(script));
        out.push('}');
        raw = tail;
    }
    out.push_str(&tex_of_text(raw));
    Some(())
}

/// A superscript and a subscript can overlap in x. Read each independently,
/// measuring any smaller index from its parent's baseline, not the page's.
fn write_script<'a>(
    body: &mut String,
    level: Role,
    spans: impl Iterator<Item = &'a StructuredSpanRecord>,
) {
    let mark = |r| if r == Role::Raised { "^{" } else { "_{" };
    let mut base = None;
    let mut nested = None;
    let mut started = false;
    for span in spans {
        if !started {
            body.push_str(mark(level));
            started = true;
        }
        let next = match role(span, base) {
            child @ (Role::Lowered | Role::Raised) => Some(child),
            _ => {
                base = span.bbox.map(|b| (span.size, b.3));
                None
            }
        };
        if nested != next {
            if nested.is_some() {
                body.push('}');
            }
            if let Some(child) = next {
                body.push_str(mark(child));
            }
            nested = next;
        }
        let text = span.text.trim();
        if level == Role::Raised && text.chars().all(|c| plain_superscript(c).is_some()) {
            body.extend(text.chars().filter_map(plain_superscript));
            continue;
        }
        let piece = tex_of_text(text);
        if ends_with_command(body) && piece.starts_with(|ch: char| ch.is_ascii_alphabetic()) {
            body.push(' ');
        }
        body.push_str(piece.trim());
    }
    if nested.is_some() {
        body.push('}');
    }
    if started {
        body.push('}');
    }
}

fn formula_spans(spans: &[StructuredSpanRecord], roles: &[Role]) -> Vec<StructuredSpanRecord> {
    let mut body = with_plain_fractions(&compact_tex(&formula_body(spans, roles)));
    let first = &spans[0].text;
    let last = &spans[spans.len() - 1].text;
    let leading = &first[..first.len() - first.trim_start().len()];
    let mut trailing = last[last.trim_end().len()..].to_string();
    let kept = body.trim_end_matches(['.', ',', ';', ':']).len();
    if kept < body.len() && kept > 0 {
        trailing.insert_str(0, &body[kept..]);
        body.truncate(kept);
    }
    let trailing = trailing.as_str();
    let formula = StructuredSpanRecord {
        text: format!("${body}$"),
        size: spans[0].size,
        is_math: true,
        bbox: spans[0].bbox,
        ..Default::default()
    };
    let gap = |text: &str| StructuredSpanRecord {
        text: text.to_string(),
        size: spans[0].size,
        ..Default::default()
    };
    [
        (!leading.is_empty()).then(|| gap(leading)),
        Some(formula),
        (!trailing.is_empty()).then(|| gap(trailing)),
    ]
    .into_iter()
    .flatten()
    .collect()
}

fn plain_superscript(ch: char) -> Option<char> {
    match ch {
        '⁺' => Some('+'),
        '⁻' => Some('-'),
        _ => raised_digit(ch),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_space_that_belongs_to_a_backslash_stays() {
        assert_eq!(compact_tex("x = 0,\\ y = 1"), "x=0,\\ y=1");
        assert_eq!(compact_tex("a \\\\ b"), "a\\\\b");
    }

    #[test]
    fn a_stacked_operator_stays_with_its_operand() {
        let mut line = super::StructuredLineRecord {
            text: "𝑑⁄𝑑𝑡 𝑦=𝑎/𝑏".into(),
            spans: ["𝑑⁄𝑑𝑡 ", "𝑦", "=𝑎/𝑏"]
                .map(|text| super::StructuredSpanRecord {
                    is_math: true,
                    text: text.into(),
                    ..Default::default()
                })
                .into(),
            ..Default::default()
        };
        assert_eq!(
            super::display_tex(&line).as_deref(),
            Some("\\frac{d}{dt}y=a/b")
        );
        line.text.push_str(" for all t");
        line.spans.push(super::StructuredSpanRecord {
            text: " for all t".into(),
            ..Default::default()
        });
        assert!(super::display_tex(&line).is_none());
        assert_eq!(
            super::with_inline_math(&line).unwrap().text,
            "$\\frac{d}{dt}y=a/b$ for all t"
        );
    }

    #[test]
    fn a_combining_hat_modifies_one_variable_even_before_a_comma() {
        assert_eq!(tex_of_text("p\u{302},q\u{302}"), "\\hat{p},\\hat{q}");
        assert_eq!(tex_of_text("p^2"), "p^2");
    }

    #[test]
    fn mathematical_italics_use_tex_variables_without_erasing_other_styles() {
        assert_eq!(tex_of_text("𝑥𝑖+𝑁=𝑡"), "xi+N=t");
        assert_eq!(tex_of_text("𝜏(𝜙) Ω‖𝑦‖"), "\\tau (\\phi ) \\Omega \\|y\\|");
        assert_eq!(tex_of_text("𝒱 ℝ"), "\\mathcal{V} \\mathbb{R}");
        assert_eq!(tex_of_text("{𝑛}"), "\\{n\\}");
    }

    #[test]
    fn letters_of_math_alphabets_take_their_latex_commands() {
        assert_eq!(
            tex_of_text("x\u{2208}\u{211D}, \u{1D49C}\u{1D524}"),
            "x\\in \\mathbb{R}, \\mathcal{A}\\mathfrak{g}"
        );
    }

    #[test]
    fn large_operators_and_delimiters_take_their_latex_names() {
        assert_eq!(
            tex_of_text("∮⋃⋂∐⋀⋁⨁⨂⨀⨄⨆⌊⌋⌈⌉"),
            "\\oint \\bigcup \\bigcap \\coprod \\bigwedge \\bigvee \\bigoplus \\bigotimes \\bigodot \\biguplus \\bigsqcup \\lfloor \\rfloor \\lceil \\rceil "
        );
    }

    #[test]
    fn the_norm_and_the_inner_product_stay_in_one_expression() {
        let spans = ["∥", "v", "∥", " = ", "⟨", "v", "|", "v", "⟩"].map(|s| StructuredSpanRecord {
            text: s.into(),
            is_math: !matches!(s, "v" | " = "),
            ..Default::default()
        });
        let line = StructuredLineRecord {
            spans: spans.into(),
            ..Default::default()
        };
        assert_eq!(
            with_inline_math(&line).unwrap().text,
            r"$\|v\|=\langle v|v\rangle$"
        );
    }

    #[test]
    fn an_inner_product_in_prose_keeps_its_unmarked_variables() {
        let line = |variable: &str| StructuredLineRecord {
            spans: [
                ("evaluate ", false),
                ("⟨", true),
                ("1 ", false),
                ("| ", true),
                (variable, false),
                ("⟩ ", true),
                ("first", false),
            ]
            .into_iter()
            .map(|(text, is_math)| StructuredSpanRecord {
                text: text.into(),
                is_math,
                ..Default::default()
            })
            .collect(),
            ..Default::default()
        };
        assert_eq!(
            with_inline_math(&line("q")).unwrap().text,
            r"evaluate $\langle1|q\rangle$ first"
        );
        assert!(with_inline_math(&line("another phrase")).is_none());
    }

    #[test]
    fn a_decimal_fraction_retains_the_point() {
        let span = StructuredSpanRecord {
            text: "3.5⁄K".into(),
            is_math: true,
            ..Default::default()
        };
        assert_eq!(fraction_tex(&span).unwrap(), r"\frac{3.5}{K}");
    }

    #[test]
    fn a_fraction_preserves_scripts_inside_its_operands() {
        let span = StructuredSpanRecord {
            text: "(4^{2.5})⁄(⟨x|y_{ij}⟩)".into(),
            is_math: true,
            ..Default::default()
        };
        assert_eq!(
            compact_tex(&fraction_tex(&span).unwrap()),
            r"\frac{4^{2.5}}{\langle x|y_{ij}\rangle}"
        );
    }

    #[test]
    fn nested_fraction_keeps_divisors_and_powers() {
        let span = StructuredSpanRecord {
            text: "(𝑢(𝑑⁄𝑑𝑡)𝑣−𝑣(𝑑⁄𝑑𝑡)𝑢)⁄(𝑢²)".into(),
            is_math: true,
            ..Default::default()
        };
        assert_eq!(
            fraction_tex(&span).unwrap(),
            r"\frac{u\frac{d}{dt}v-v\frac{d}{dt}u}{u^{2}}"
        );
    }

    #[test]
    fn raised_unicode_digits_get_only_one_script() {
        let spans = [StructuredSpanRecord {
            text: "⁻¹²".into(),
            ..Default::default()
        }];
        let mut tex = String::from("10");
        write_script(&mut tex, Role::Raised, spans.iter());
        assert_eq!(tex, "10^{-12}");
    }
}
