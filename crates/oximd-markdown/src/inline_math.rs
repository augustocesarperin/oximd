use oximd_core::{StructuredLineRecord, StructuredSpanRecord};

const SCRIPT_MAX_SIZE_RATIO: f64 = 0.85;
const SCRIPT_RAISE_MIN_EM: f64 = 0.2;
const SCRIPT_DROP_MIN_EM: f64 = 0.1;
const MARKS: &[char] = &['•', '∗', '†', '‡', '§', '¶', '◦', '·', '∙'];
const DELIMITERS: &[char] = &['⟨', '⟩', '(', ')', '[', ']', '|', '‖', '∥', '/'];
const OPERATORS: &str = "0123456789=+-−()[]{},.:;/<>|!'*·×÷";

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
    let base = main_baseline(&line.spans);
    let roles: Vec<Role> = line.spans.iter().map(|span| role(span, base)).collect();
    let mut spans: Vec<StructuredSpanRecord> = Vec::with_capacity(line.spans.len());
    let mut index = 0;
    let mut formulas = 0;
    while index < line.spans.len() {
        if roles[index] != Role::Math {
            spans.push(line.spans[index].clone());
            index += 1;
            continue;
        }
        let end = closing_brackets(&line.spans, &roles, index, formula_end(&roles, index));
        let run = &line.spans[index..end];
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

fn has_substance(ch: char) -> bool {
    ch.is_alphanumeric() || (!ch.is_ascii() && !DELIMITERS.contains(&ch) && !MARKS.contains(&ch))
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
    Some(tagged(formula_body(&line.spans, &roles)))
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
    for (span, role) in spans.iter().zip(roles) {
        match role {
            Role::Raised | Role::Lowered => {
                body.truncate(body.trim_end().len());
                let mark = if *role == Role::Raised { '^' } else { '_' };
                body.push_str(&format!("{mark}{{{}}}", latex(span.text.trim()).trim()));
            }
            _ => body.push_str(&latex(&span.text)),
        }
    }
    body.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn formula_spans(spans: &[StructuredSpanRecord], roles: &[Role]) -> Vec<StructuredSpanRecord> {
    let mut body = formula_body(spans, roles);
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
