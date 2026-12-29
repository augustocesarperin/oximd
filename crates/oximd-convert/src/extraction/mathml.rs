use super::dom::{Dom, Element, NodeId};

const MAX_DEPTH: usize = 64;

pub(crate) fn tex(dom: &Dom, id: NodeId) -> String {
    expression(dom, id, 0)
}

fn expression(dom: &Dom, id: NodeId, depth: usize) -> String {
    let el = dom.element(id);
    let name = el.map_or("", Element::name);
    let parts: Vec<NodeId> = dom
        .children(id)
        .iter()
        .copied()
        .filter(|&child| dom.element(child).is_some())
        .collect();
    if parts.is_empty() || depth > MAX_DEPTH {
        return token(name, &dom.text_content(id));
    }
    let part = |index: usize| {
        parts
            .get(index)
            .map_or_else(String::new, |&child| expression(dom, child, depth + 1))
    };
    let joined = |separator: &str| {
        let parts: Vec<String> = parts
            .iter()
            .map(|&child| expression(dom, child, depth + 1))
            .collect();
        parts.join(separator)
    };
    let is_token = |index: usize| {
        parts
            .get(index)
            .and_then(|&child| dom.element(child))
            .is_some_and(|el| matches!(el.name(), "mi" | "mn" | "mo"))
    };
    let base = || {
        if is_token(0) {
            part(0)
        } else {
            format!("{{{}}}", part(0))
        }
    };
    let is_operator = parts
        .first()
        .and_then(|&child| dom.element(child))
        .is_some_and(|el| el.name() == "mo");
    match name {
        "semantics" => part(0),
        "mphantom" => String::new(),
        "mfrac" => format!("\\frac{{{}}}{{{}}}", part(0), part(1)),
        "msqrt" => format!("\\sqrt{{{}}}", joined("")),
        "mroot" => format!("\\sqrt[{}]{{{}}}", part(1), part(0)),
        "msub" | "munder" => base() + &script('_', &part(1)),
        "msup" => base() + &script('^', &part(1)),
        "mover" if is_operator => base() + &script('^', &part(1)),
        "mover" => format!("\\overset{{{}}}{{{}}}", part(1), part(0)),
        "msubsup" | "munderover" => base() + &script('_', &part(1)) + &script('^', &part(2)),
        "mtable" => format!("\\begin{{matrix}}{}\\end{{matrix}}", joined(" \\\\ ")),
        "mtr" | "mlabeledtr" => joined(" & "),
        "mfenced" => {
            let mark = |key: &str, default: &str| {
                let text = el.and_then(|el| el.attr(key)).unwrap_or(default);
                escaped(text.trim())
            };
            let separator: String = mark("separators", ",").chars().take(1).collect();
            mark("open", "(") + &joined(&separator) + &mark("close", ")")
        }
        _ => joined(""),
    }
}

pub(crate) fn script(mark: char, text: &str) -> String {
    let is_a_prime = mark == '^' && text.trim_matches('\'').is_empty();
    match text.chars().count() {
        _ if is_a_prime => text.to_string(),
        0 => String::new(),
        1 => format!("{mark}{text}"),
        _ => format!("{mark}{{{text}}}"),
    }
}

fn token(name: &str, text: &str) -> String {
    let text: String = text
        .trim_ascii()
        .chars()
        .filter(|ch| !matches!(ch, '\u{200b}' | '\u{2061}'..='\u{2064}'))
        .map(|ch| if ch == '\u{a0}' { ' ' } else { ch })
        .collect();
    let is_word = text.chars().nth(1).is_some() && text.chars().all(char::is_alphabetic);
    match name {
        "annotation" | "annotation-xml" | "mphantom" | "none" | "mprescripts" => String::new(),
        "mspace" => " ".to_string(),
        "mtext" | "ms" if !text.is_empty() => format!("\\text{{{}}}", escaped(&text)),
        "mi" | "mo" if is_word => format!("\\mathrm{{{text}}}"),
        "mi" | "mn" | "mo" => escaped(&text),
        _ => text,
    }
}

pub(crate) fn escaped(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\backslash "),
            '{' | '}' | '%' | '#' | '&' | '$' | '_' => out.extend(['\\', ch]),
            _ => out.push(ch),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extraction::dom::parse;

    fn tex_of(inner: &str) -> String {
        let dom = parse(&format!("<math>{inner}</math>"), false);
        let math = dom.elements_named(dom.document(), "math").next().unwrap();
        tex(&dom, math)
    }

    #[test]
    fn fractions_powers_indices_and_roots_keep_their_structure() {
        assert_eq!(
            tex_of("<mfrac><mn>1</mn><mn>2</mn></mfrac>"),
            r"\frac{1}{2}"
        );
        assert_eq!(
            tex_of(
                "<mrow><msup><mi>x</mi><mn>2</mn></msup><mo>+</mo><msub><mi>y</mi><mrow><mi>i</mi><mo>+</mo><mn>1</mn></mrow></msub></mrow>"
            ),
            "x^2+y_{i+1}"
        );
        assert_eq!(tex_of("<msup><mi>f</mi><mo>'</mo></msup>"), "f'");
        assert_eq!(
            tex_of(
                "<msubsup><mi>a</mi><mn>0</mn><mi>n</mi></msubsup><msqrt><mi>b</mi><mi>c</mi></msqrt><mroot><mi>z</mi><mn>3</mn></mroot>"
            ),
            r"a_0^n\sqrt{bc}\sqrt[3]{z}"
        );
        assert_eq!(
            tex_of(
                "<msup><mrow><mo>(</mo><mi>a</mi><mo>+</mo><mi>b</mi><mo>)</mo></mrow><mn>2</mn></msup>"
            ),
            "{(a+b)}^2"
        );
    }

    #[test]
    fn limits_accents_names_and_tables_are_written_as_tex() {
        assert_eq!(
            tex_of(
                "<munderover><mo>∑</mo><mrow><mi>i</mi><mo>=</mo><mn>1</mn></mrow><mi>n</mi></munderover>"
            ),
            "∑_{i=1}^n"
        );
        assert_eq!(
            tex_of("<mover><mi>x</mi><mo>→</mo></mover>"),
            r"\overset{→}{x}"
        );
        assert_eq!(
            tex_of("<mi>sin</mi><mo>&#x2061;</mo><mi>x</mi><mtext>if 5% </mtext>"),
            r"\mathrm{sin}x\text{if 5\%}"
        );
        assert_eq!(
            tex_of(
                "<mtable><mtr><mtd><mn>1</mn></mtd><mtd><mn>0</mn></mtd></mtr><mtr><mtd><mn>0</mn></mtd><mtd><mn>1</mn></mtd></mtr></mtable>"
            ),
            r"\begin{matrix}1 & 0 \\ 0 & 1\end{matrix}"
        );
    }

    #[test]
    fn math_without_markup_is_its_text() {
        assert_eq!(tex_of(" a = b "), "a = b");
    }

    #[test]
    fn deeply_nested_math_does_not_exhaust_the_stack() {
        let depth = 20_000;
        let nested = format!(
            "{}<mi>x</mi>{}",
            "<msqrt>".repeat(depth),
            "</msqrt>".repeat(depth)
        );
        assert!(tex_of(&nested).contains('x'));
    }
}
