use oximd_core::{SCRIPT_MAX_SIZE_RATIO, StructuredLineRecord, StructuredSpanRecord};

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
    let base = main_baseline(&source);
    let roles: Vec<Role> = source.iter().map(|span| role(span, base)).collect();
    let mut spans: Vec<StructuredSpanRecord> = Vec::with_capacity(source.len());
    let mut index = 0;
    let mut formulas = 0;
    while index < source.len() {
        if roles[index] != Role::Math {
            spans.push(source[index].clone());
            index += 1;
            continue;
        }
        let end = closing_brackets(&source, &roles, index, formula_end(&roles, index));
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
        .max_by_key(|span| span.text.chars().filter(|ch| !ch.is_whitespace()).count())?;
    main.bbox.map(|bbox| (main.size, bbox.3))
}

fn role(span: &StructuredSpanRecord, base: Option<(f64, f64)>) -> Role {
    let text = span.text.trim();
    if let (Some((size, baseline)), Some(bbox)) = (base, span.bbox) {
        if !text.is_empty() && span.size <= size * SCRIPT_MAX_SIZE_RATIO {
            if bbox.3 <= baseline - size * SCRIPT_RAISE_MIN_EM {
                return Role::Raised;
            }
            if bbox.3 >= baseline + size * SCRIPT_DROP_MIN_EM {
                return Role::Lowered;
            }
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

fn formula_end(roles: &[Role], start: usize) -> usize {
    let mut end = start + 1;
    loop {
        while end < roles.len() && matches!(roles[end], Role::Math | Role::Raised | Role::Lowered) {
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
    Some(compact_tex(&tagged(formula_body(&line.spans, &roles))))
}

fn compact_tex(body: &str) -> String {
    let mut out = String::with_capacity(body.len());
    let mut spaced = false;
    for ch in body.chars() {
        if ch.is_whitespace() {
            spaced = !out.is_empty();
            continue;
        }
        if spaced && keeps_space_before(&out, ch) {
            out.push(' ');
        }
        spaced = false;
        out.push(ch);
    }
    out
}

fn keeps_space_before(tex: &str, next: char) -> bool {
    if ends_with_command(tex) {
        return next.is_ascii_alphabetic();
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
        Some(number)
            if !number.is_empty() && number.chars().all(|ch| ch.is_ascii_digit() || ch == '.') =>
        {
            format!("{} \\tag{{{number}}}", body[..open].trim_end())
        }
        _ => body,
    }
}

fn formula_body(spans: &[StructuredSpanRecord], roles: &[Role]) -> String {
    let mut body = String::new();
    let mut open_script = None;
    for (span, &role) in spans.iter().zip(roles) {
        match role {
            Role::Raised | Role::Lowered => {
                let piece = latex(span.text.trim());
                let piece = piece.trim();
                if open_script == Some(role) && body.ends_with('}') {
                    body.pop();
                    if ends_with_command(&body)
                        && piece.starts_with(|ch: char| ch.is_ascii_alphabetic())
                    {
                        body.push(' ');
                    }
                    body.push_str(piece);
                    body.push('}');
                } else {
                    body.truncate(body.trim_end().len());
                    let mark = if role == Role::Raised { '^' } else { '_' };
                    body.push_str(&format!("{mark}{{{piece}}}"));
                }
                open_script = Some(role);
            }
            _ if open_script.is_some() && span.text.trim().is_empty() => {}
            _ => {
                body.push_str(&latex(&span.text));
                open_script = None;
            }
        }
    }
    body.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn formula_spans(spans: &[StructuredSpanRecord], roles: &[Role]) -> Vec<StructuredSpanRecord> {
    let mut body = compact_tex(&formula_body(spans, roles));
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

fn latex(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        if let Some(letter) = oximd_core::math_letter_latex(ch) {
            out.push_str(&letter);
            continue;
        }
        match latex_symbol(ch) {
            Some(command) => {
                out.push_str(command);
                if command.starts_with('\\') {
                    out.push(' ');
                }
            }
            None => out.push(ch),
        }
    }
    out
}

fn latex_symbol(ch: char) -> Option<&'static str> {
    Some(match ch {
        'α' => "\\alpha",
        'β' => "\\beta",
        'γ' => "\\gamma",
        'δ' => "\\delta",
        'ε' | 'ϵ' => "\\epsilon",
        'ζ' => "\\zeta",
        'η' => "\\eta",
        'θ' => "\\theta",
        'ι' => "\\iota",
        'κ' => "\\kappa",
        'λ' => "\\lambda",
        'μ' => "\\mu",
        'ν' => "\\nu",
        'ξ' => "\\xi",
        'π' => "\\pi",
        'ρ' => "\\rho",
        'σ' => "\\sigma",
        'τ' => "\\tau",
        'υ' => "\\upsilon",
        'φ' | 'ϕ' => "\\phi",
        'χ' => "\\chi",
        'ψ' => "\\psi",
        'ω' => "\\omega",
        'Γ' => "\\Gamma",
        'Δ' => "\\Delta",
        'Θ' => "\\Theta",
        'Λ' => "\\Lambda",
        'Ξ' => "\\Xi",
        'Π' => "\\Pi",
        'Σ' => "\\Sigma",
        'Φ' => "\\Phi",
        'Ψ' => "\\Psi",
        'Ω' => "\\Omega",
        '≤' => "\\leq",
        '≥' => "\\geq",
        '≠' => "\\neq",
        '≈' => "\\approx",
        '≡' => "\\equiv",
        '∼' => "\\sim",
        '∈' => "\\in",
        '∉' => "\\notin",
        '⊂' => "\\subset",
        '⊆' => "\\subseteq",
        '⊃' => "\\supset",
        '⊇' => "\\supseteq",
        '∪' => "\\cup",
        '∩' => "\\cap",
        '∖' | '\\' => "\\setminus",
        '∅' => "\\emptyset",
        '∀' => "\\forall",
        '∃' => "\\exists",
        '¬' => "\\neg",
        '∧' => "\\wedge",
        '∨' => "\\vee",
        '∑' => "\\sum",
        '∏' => "\\prod",
        '∫' => "\\int",
        '∮' => "\\oint",
        '⋃' => "\\bigcup",
        '⋂' => "\\bigcap",
        '∐' => "\\coprod",
        '⋀' => "\\bigwedge",
        '⋁' => "\\bigvee",
        '⨁' => "\\bigoplus",
        '⨂' => "\\bigotimes",
        '⨀' => "\\bigodot",
        '⨄' => "\\biguplus",
        '⨆' => "\\bigsqcup",
        '⌊' => "\\lfloor",
        '⌋' => "\\rfloor",
        '⌈' => "\\lceil",
        '⌉' => "\\rceil",
        '∂' => "\\partial",
        '∇' => "\\nabla",
        '∞' => "\\infty",
        '→' => "\\rightarrow",
        '←' => "\\leftarrow",
        '↔' => "\\leftrightarrow",
        '⇒' => "\\Rightarrow",
        '⇐' => "\\Leftarrow",
        '⇔' => "\\Leftrightarrow",
        '↦' => "\\mapsto",
        '×' => "\\times",
        '·' | '⋅' => "\\cdot",
        '±' => "\\pm",
        '∓' => "\\mp",
        '⊗' => "\\otimes",
        '⊕' => "\\oplus",
        '∘' => "\\circ",
        '√' => "\\sqrt",
        '⟨' => "\\langle",
        '⟩' => "\\rangle",
        '∥' => "\\|",
        '…' => "\\ldots",
        '⋯' => "\\cdots",
        '∗' => "*",
        '−' => "-",
        '′' => "'",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::latex;

    #[test]
    fn letters_of_math_alphabets_take_their_latex_commands() {
        assert_eq!(
            latex("x\u{2208}\u{211D}, \u{1D49C}\u{1D524}"),
            "x\\in \\mathbb{R}, \\mathcal{A}\\mathfrak{g}"
        );
    }

    #[test]
    fn large_operators_and_delimiters_take_their_latex_names() {
        assert_eq!(
            latex("∮⋃⋂∐⋀⋁⨁⨂⨀⨄⨆⌊⌋⌈⌉"),
            "\\oint \\bigcup \\bigcap \\coprod \\bigwedge \\bigvee \\bigoplus \\bigotimes \\bigodot \\biguplus \\bigsqcup \\lfloor \\rfloor \\lceil \\rceil "
        );
    }
}
