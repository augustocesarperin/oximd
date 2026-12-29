use unicode_normalization::UnicodeNormalization;

use super::xml::Element;
use crate::extraction::mathml::{escaped, script};

const MAX_DEPTH: usize = 64;
const LONGEST_COMMAND: usize = 24;
const FUNCTIONS: [&str; 32] = [
    "arccos", "arcsin", "arctan", "arg", "cos", "cosh", "cot", "coth", "csc", "deg", "det", "dim",
    "exp", "gcd", "hom", "inf", "ker", "lg", "lim", "liminf", "limsup", "ln", "log", "max", "min",
    "Pr", "sec", "sin", "sinh", "sup", "tan", "tanh",
];

pub(super) fn tex(node: Element<'_>) -> String {
    let written = Writer { rows: false }.row(node, 0);
    let mut out = String::new();
    for ch in written.chars() {
        if !ch.is_whitespace() {
            out.push(ch);
        } else if !out.ends_with(' ') {
            out.push(' ');
        }
    }
    out
}

#[derive(Clone, Copy)]
struct Writer {
    rows: bool,
}

impl Writer {
    fn row(self, node: Element<'_>, depth: usize) -> String {
        let mut out = String::new();
        for child in node.children() {
            push(&mut out, &self.expression(child, depth + 1));
        }
        out
    }

    fn part(self, node: Element<'_>, name: &str, depth: usize) -> String {
        let inner = Self { rows: false };
        node.child(name)
            .map_or_else(String::new, |part| inner.row(part, depth))
    }

    fn expression(self, node: Element<'_>, depth: usize) -> String {
        if depth > MAX_DEPTH {
            let text = node.descendants().filter(|node| node.is("m:t"));
            return escaped(&text.map(Element::text).collect::<String>());
        }
        let part = |name: &str| self.part(node, name, depth);
        let setting = |name: &str| {
            let properties = node.children().find(|child| child.name().ends_with("Pr"))?;
            properties.child(name)
        };
        let sign = |name: &str, usual: &'static str| match setting(name) {
            Some(sign) => sign.attr("m:val").unwrap_or_default(),
            None => usual,
        };
        let is_set = |name: &str| {
            setting(name)
                .is_some_and(|node| !matches!(node.attr("m:val"), Some("0" | "off" | "false")))
        };
        let scripts = |below: &str, above: &str| script('_', below) + &script('^', above);
        match node.name() {
            "m:r" => self.run(node),
            "m:f" => {
                let (above, below) = (part("m:num"), part("m:den"));
                match sign("m:type", "bar") {
                    "lin" => format!("{}/{}", beside_a_slash(above), beside_a_slash(below)),
                    "noBar" => format!("{{{above} \\atop {below}}}"),
                    _ => format!("\\frac{{{above}}}{{{below}}}"),
                }
            }
            "m:rad" => match part("m:deg") {
                degree if degree.is_empty() || is_set("m:degHide") => {
                    format!("\\sqrt{{{}}}", part("m:e"))
                }
                degree => format!("\\sqrt[{degree}]{{{}}}", part("m:e")),
            },
            "m:sSup" => grouped(part("m:e")) + &script('^', &part("m:sup")),
            "m:sSub" => grouped(part("m:e")) + &script('_', &part("m:sub")),
            "m:sSubSup" => grouped(part("m:e")) + &scripts(&part("m:sub"), &part("m:sup")),
            "m:sPre" => {
                let scripts = scripts(&part("m:sub"), &part("m:sup"));
                format!("{{}}{scripts}{}", grouped(part("m:e")))
            }
            "m:nary" => {
                let scripts = scripts(&part("m:sub"), &part("m:sup"));
                format!("{}{scripts} {}", escaped(sign("m:chr", "∫")), part("m:e"))
            }
            "m:d" => self.delimited(
                node,
                [
                    sign("m:begChr", "("),
                    sign("m:sepChr", "|"),
                    sign("m:endChr", ")"),
                ],
                depth,
            ),
            "m:m" => format!(
                "\\begin{{matrix}}{}\\end{{matrix}}",
                self.cells(node, depth)
            ),
            "m:eqArr" => format!(
                "\\begin{{aligned}}{}\\end{{aligned}}",
                self.lines(node, depth)
            ),
            "m:func" => {
                let mut out = part("m:fName");
                push(&mut out, " ");
                push(&mut out, &part("m:e"));
                out
            }
            "m:acc" => format!("{}{{{}}}", accent(sign("m:chr", "\u{302}")), part("m:e")),
            "m:bar" => {
                let line = if sign("m:pos", "bot") == "top" {
                    "overline"
                } else {
                    "underline"
                };
                format!("\\{line}{{{}}}", part("m:e"))
            }
            "m:limLow" => limit(&part("m:e"), &part("m:lim"), '_', "underset"),
            "m:limUpp" => limit(&part("m:e"), &part("m:lim"), '^', "overset"),
            "m:groupChr" => {
                let (inner, is_above) = (part("m:e"), sign("m:pos", "bot") == "top");
                match sign("m:chr", "⏟") {
                    "⏞" => format!("\\overbrace{{{inner}}}"),
                    "⏟" => format!("\\underbrace{{{inner}}}"),
                    sign if is_above => format!("\\overset{{{sign}}}{{{inner}}}"),
                    sign => format!("\\underset{{{sign}}}{{{inner}}}"),
                }
            }
            "m:borderBox" => format!("\\boxed{{{}}}", part("m:e")),
            "m:phant" if setting("m:show").is_some() && !is_set("m:show") => String::new(),
            "w:del" | "w:moveFrom" => String::new(),
            name if name.ends_with("Pr") => String::new(),
            _ => self.row(node, depth),
        }
    }

    fn delimited(self, node: Element<'_>, signs: [&str; 3], depth: usize) -> String {
        let [open, between, close] = signs;
        let mut parts = node.all("m:e");
        if let (Some(only), None) = (parts.next(), parts.next()) {
            let mut inside = only
                .children()
                .filter(|child| !child.name().ends_with("Pr"));
            let inner = match (inside.next(), inside.next()) {
                (Some(inner), None) => Some(inner),
                _ => None,
            };
            let matrix = match (open, close) {
                ("(", ")") => Some("pmatrix"),
                ("[", "]") => Some("bmatrix"),
                ("|", "|") => Some("vmatrix"),
                _ => None,
            };
            match (inner.map(Element::name), inner, matrix) {
                (Some("m:m"), Some(inner), Some(matrix)) => {
                    let cells = self.cells(inner, depth);
                    return format!("\\begin{{{matrix}}}{cells}\\end{{{matrix}}}");
                }
                (Some("m:m"), Some(inner), _)
                    if (open, close) == ("{", "")
                        && inner.all("m:mr").all(|row| row.all("m:e").count() <= 2) =>
                {
                    let cells = self.cells(inner, depth);
                    return format!("\\begin{{cases}}{cells}\\end{{cases}}");
                }
                (Some("m:eqArr"), Some(inner), _) if (open, close) == ("{", "") => {
                    let lines = self.lines(inner, depth);
                    return format!("\\begin{{cases}}{lines}\\end{{cases}}");
                }
                _ => {}
            }
        }
        let parts: Vec<String> = node
            .all("m:e")
            .map(|part| Self { rows: false }.row(part, depth))
            .collect();
        escaped(open) + &parts.join(&escaped(between)) + &escaped(close)
    }

    fn cells(self, matrix: Element<'_>, depth: usize) -> String {
        let row = |row: Element<'_>| {
            let cells = row
                .all("m:e")
                .map(|cell| Self { rows: false }.row(cell, depth));
            cells.collect::<Vec<_>>().join(" & ")
        };
        matrix
            .all("m:mr")
            .map(row)
            .collect::<Vec<_>>()
            .join(" \\\\ ")
    }

    fn lines(self, array: Element<'_>, depth: usize) -> String {
        let line = |line: Element<'_>| {
            let text = Self { rows: true }.row(line, depth);
            match text.rsplit_once("\\#") {
                Some((formula, number)) => {
                    let number = number.trim().trim_matches(['(', ')']);
                    format!("{formula} \\tag{{{number}}}")
                }
                None => text,
            }
        };
        array
            .all("m:e")
            .map(line)
            .collect::<Vec<_>>()
            .join(" \\\\ ")
    }

    fn run(self, node: Element<'_>) -> String {
        let text: String = node
            .children()
            .filter(|child| matches!(child.name(), "m:t" | "w:t"))
            .map(Element::text)
            .collect();
        let properties = node.child("m:rPr");
        let value = |name: &str| properties.and_then(|node| node.child(name)?.attr("m:val"));
        if properties.is_some_and(|node| node.child("m:nor").is_some()) {
            return if text.trim().is_empty() {
                text
            } else {
                format!("\\text{{{}}}", escaped(&text))
            };
        }
        let alphabet = match (value("m:scr"), value("m:sty")) {
            (Some("double-struck"), _) => Some("mathbb"),
            (Some("script"), _) => Some("mathcal"),
            (Some("fraktur"), _) => Some("mathfrak"),
            (_, Some("b" | "bi")) => Some("mathbf"),
            _ => None,
        };
        let mut out = String::new();
        for word in text.split_inclusive(|ch: char| !ch.is_alphabetic()) {
            let letters = word.trim_end_matches(|ch: char| !ch.is_alphabetic());
            let is_name = value("m:sty") == Some("p") && letters.chars().nth(1).is_some();
            let written = match alphabet {
                Some(alphabet) if !letters.is_empty() => {
                    format!("\\{alphabet}{{{}}}", letters.nfkc().collect::<String>())
                }
                _ if FUNCTIONS.contains(&letters) => format!("\\{letters}"),
                _ if is_name && letters == "mod" => "\\bmod".to_owned(),
                _ if is_name => format!("\\mathrm{{{letters}}}"),
                _ => letters.chars().map(letter).collect(),
            };
            push(&mut out, &written);
            for sign in word[letters.len()..].chars() {
                match sign {
                    '&' if self.rows => out.push('&'),
                    '\u{2061}'..='\u{2064}' | '\u{200b}' => {}
                    sign => out.push_str(&escaped(sign.encode_utf8(&mut [0; 4]))),
                }
            }
        }
        out
    }
}

fn letter(ch: char) -> String {
    let plain: String = ch.nfkc().collect();
    let alphabet = match u32::from(ch) {
        0x1D400..=0x1D433
        | 0x1D468..=0x1D49B
        | 0x1D6A8..=0x1D6E1
        | 0x1D71C..=0x1D755
        | 0x1D7CE..=0x1D7D7 => "mathbf",
        0x1D49C..=0x1D503 => "mathcal",
        0x1D504..=0x1D537 | 0x1D56C..=0x1D59F => "mathfrak",
        0x1D538..=0x1D56B | 0x1D7D8..=0x1D7E1 => "mathbb",
        0x1D434..=0x1D467 | 0x1D5A0..=0x1D7FF => return plain,
        _ => return ch.to_string(),
    };
    format!("\\{alphabet}{{{plain}}}")
}

fn push(out: &mut String, next: &str) {
    let is_a_letter = |ch: char| ch.is_ascii_alphabetic();
    let mut end = out.chars().rev().take(LONGEST_COMMAND);
    let ends_in_a_command =
        out.ends_with(is_a_letter) && end.find(|&ch| !is_a_letter(ch)) == Some('\\');
    if ends_in_a_command && next.starts_with(is_a_letter) {
        out.push(' ');
    }
    out.push_str(next);
}

fn grouped(text: String) -> String {
    let after_name = text
        .strip_prefix('\\')
        .map(|command| command.trim_start_matches(|ch: char| ch.is_ascii_alphabetic()));
    let is_one_command = after_name.is_some_and(|rest| {
        let argument = rest
            .strip_prefix('{')
            .and_then(|rest| rest.strip_suffix('}'));
        rest.is_empty() || argument.is_some_and(|argument| !argument.contains(['{', '}']))
    });
    let is_a_word = !text.is_empty() && text.chars().all(char::is_alphanumeric);
    if is_one_command || is_a_word || text.chars().count() == 1 {
        text
    } else {
        format!("{{{text}}}")
    }
}

fn beside_a_slash(text: String) -> String {
    let mut depth = 0;
    let is_a_sum = text.chars().enumerate().any(|(at, ch)| {
        match ch {
            '{' | '(' | '[' => depth += 1,
            '}' | ')' | ']' => depth -= 1,
            _ => {}
        }
        at > 0 && depth == 0 && matches!(ch, '+' | '-' | '−' | '±' | '=' | ' ' | ',')
    });
    if is_a_sum {
        format!("{{{text}}}")
    } else {
        text
    }
}

fn limit(base: &str, limit: &str, mark: char, command: &str) -> String {
    let name = base.trim();
    if name
        .strip_prefix('\\')
        .is_some_and(|name| FUNCTIONS.contains(&name))
    {
        name.to_owned() + &script(mark, limit)
    } else {
        format!("\\{command}{{{limit}}}{{{base}}}")
    }
}

fn accent(sign: &str) -> &'static str {
    match sign.chars().next() {
        Some('\u{300}' | '`') => "\\grave",
        Some('\u{301}' | '´') => "\\acute",
        Some('\u{303}' | '~' | '˜') => "\\tilde",
        Some('\u{304}' | '\u{305}' | '¯') => "\\bar",
        Some('\u{306}' | '˘') => "\\breve",
        Some('\u{307}' | '˙') => "\\dot",
        Some('\u{308}' | '¨') => "\\ddot",
        Some('\u{20db}') => "\\dddot",
        Some('\u{30c}' | 'ˇ') => "\\check",
        Some('\u{20d7}' | '\u{20d1}' | '→') => "\\vec",
        _ => "\\hat",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::extraction::office::xml::Tree;

    fn tex_of(inner: &str) -> String {
        let source = format!(
            "<m:oMath xmlns:m='http://schemas.openxmlformats.org/officeDocument/2006/math'>{inner}</m:oMath>"
        );
        tex(Tree::parse(source.as_bytes()).unwrap().root())
            .trim()
            .to_owned()
    }

    fn r(text: &str) -> String {
        format!("<m:r><m:t>{text}</m:t></m:r>")
    }

    #[test]
    fn fractions_roots_and_scripts_keep_their_structure() {
        let half = format!(
            "<m:f><m:num>{}</m:num><m:den>{}</m:den></m:f>",
            r("1"),
            r("2")
        );
        assert_eq!(tex_of(&half), r"\frac{1}{2}");
        let flat = |above: &str| {
            let sides = format!("<m:num>{above}</m:num><m:den>{}</m:den>", r("2"));
            tex_of(&format!(
                "<m:f><m:fPr><m:type m:val='lin'/></m:fPr>{sides}</m:f>"
            ))
        };
        assert_eq!(flat(&r("a+b")), "{a+b}/2");
        assert_eq!(flat(&r("-(a+b)")), "-(a+b)/2");
        assert_eq!(
            tex_of(&format!(
                "<m:sSup><m:e>{}</m:e><m:sup>{}</m:sup></m:sSup>{}<m:sSub><m:e>{}</m:e><m:sub>{}</m:sub></m:sSub>",
                r("x"),
                r("2"),
                r("+"),
                r("(a+b)"),
                r("i+1")
            )),
            "x^2+{(a+b)}_{i+1}"
        );
        assert_eq!(
            tex_of(&format!(
                "<m:rad><m:radPr><m:degHide m:val='1'/></m:radPr><m:deg/><m:e>{}</m:e></m:rad>
                 <m:rad><m:deg>{}</m:deg><m:e>{}</m:e></m:rad>",
                r("b"),
                r("3"),
                r("z")
            )),
            r"\sqrt{b}\sqrt[3]{z}"
        );
    }

    #[test]
    fn sums_functions_limits_and_accents_are_named_as_latex_names_them() {
        assert_eq!(
            tex_of(&format!(
                "<m:nary><m:naryPr><m:chr m:val='∑'/></m:naryPr><m:sub>{}</m:sub><m:sup>{}</m:sup><m:e>{}</m:e></m:nary>",
                r("i=1"),
                r("n"),
                r("x")
            )),
            "∑_{i=1}^n x"
        );
        assert_eq!(
            tex_of(&format!(
                "<m:func><m:fName><m:r><m:rPr><m:sty m:val='p'/></m:rPr><m:t>sin</m:t></m:r></m:fName><m:e>{}</m:e></m:func>",
                r("x")
            )),
            r"\sin x"
        );
        assert_eq!(
            tex_of(&format!(
                "<m:limLow><m:e>{}</m:e><m:lim>{}</m:lim></m:limLow>",
                r("lim"),
                r("x→0")
            )),
            r"\lim_{x→0}"
        );
        assert_eq!(
            tex_of(&format!(
                "<m:acc><m:accPr><m:chr m:val='&#x303;'/></m:accPr><m:e>{}</m:e></m:acc><m:acc><m:e>{}</m:e></m:acc>",
                r("x"),
                r("y")
            )),
            r"\tilde{x}\hat{y}"
        );
    }

    #[test]
    fn brackets_matrices_cases_and_numbered_lines() {
        let matrix = format!(
            "<m:m><m:mr><m:e>{}</m:e><m:e>{}</m:e></m:mr><m:mr><m:e>{}</m:e><m:e>{}</m:e></m:mr></m:m>",
            r("a"),
            r("b"),
            r("c"),
            r("d")
        );
        assert_eq!(
            tex_of(&format!("<m:d><m:e>{matrix}</m:e></m:d>")),
            r"\begin{pmatrix}a & b \\ c & d\end{pmatrix}"
        );
        assert_eq!(
            tex_of(&format!(
                "<m:d><m:e>{}</m:e><m:e>{}</m:e></m:d>",
                r("a"),
                r("b")
            )),
            "(a|b)"
        );
        assert_eq!(
            tex_of(&format!(
                "<m:d><m:dPr><m:begChr m:val='{{'/><m:endChr m:val=''/></m:dPr><m:e><m:eqArr><m:e>{}</m:e><m:e>{}</m:e></m:eqArr></m:e></m:d>",
                r("1, &amp;x&gt;0"),
                r("0, &amp;x≤0")
            )),
            r"\begin{cases}1, &x>0 \\ 0, &x≤0\end{cases}"
        );
        assert_eq!(
            tex_of(&format!(
                "<m:d><m:dPr><m:begChr m:val='{{'/><m:endChr m:val=''/></m:dPr><m:e>{matrix}</m:e></m:d>"
            )),
            r"\begin{cases}a & b \\ c & d\end{cases}"
        );
        assert_eq!(
            tex_of(&format!("<m:eqArr><m:e>{}</m:e></m:eqArr>", r("E=m#(1.2)"))),
            r"\begin{aligned}E=m \tag{1.2}\end{aligned}"
        );
    }

    #[test]
    fn letters_and_text_are_written_in_their_alphabet() {
        assert_eq!(tex_of(&r("𝑥+𝐀∈ℝ")), r"x+\mathbf{A}∈ℝ");
        assert_eq!(
            tex_of("<m:r><m:rPr><m:sty m:val='p'/></m:rPr><m:t>mod</m:t></m:r>"),
            r"\bmod"
        );
        assert_eq!(
            tex_of("<m:r><m:rPr><m:scr m:val='double-struck'/></m:rPr><m:t>E</m:t></m:r>"),
            r"\mathbb{E}"
        );
        assert_eq!(
            tex_of("<m:r><m:rPr><m:nor/></m:rPr><m:t>if 5%</m:t></m:r>"),
            r"\text{if 5\%}"
        );
    }

    #[test]
    fn a_formula_nested_without_end_does_not_exhaust_the_stack() {
        let depth = 5_000;
        let nested = "<m:rad><m:e>".repeat(depth) + &r("x") + &"</m:e></m:rad>".repeat(depth);
        assert!(tex_of(&nested).contains('x'));
    }
}
