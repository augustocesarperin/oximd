use std::collections::HashMap;
use std::sync::LazyLock;

use crate::math_letter_latex;

pub fn tex_of_text(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::with_capacity(text.len());
    let mut index = 0;
    while index < chars.len() {
        let ch = chars[index];
        let next = chars.get(index + 1).copied();
        if ch.is_alphabetic()
            && let Some(accent) = next.and_then(tex_accent)
        {
            let letter = tex_char(ch).unwrap_or_else(|| ch.to_string());
            out.push_str(&format!("{accent}{{{letter}}}"));
            index += 2;
            continue;
        }
        let digits: String = chars[index..]
            .iter()
            .map_while(|&ch| raised_digit(ch))
            .collect();
        if !digits.is_empty() {
            out.push_str(&format!("^{{{digits}}}"));
            index += digits.len();
            continue;
        }
        if ch == '^' && next.is_some_and(char::is_alphanumeric) {
            out.push(ch);
            index += 1;
            continue;
        }
        if let Some(dots) = three_dots(&chars[index..]) {
            out.push_str(dots);
            index += 3;
            continue;
        }
        match tex_char(ch) {
            Some(tex) => {
                out.push_str(&tex);
                if tex.starts_with('\\') && tex.ends_with(|ch: char| ch.is_ascii_alphabetic()) {
                    out.push(' ');
                }
            }
            None => out.push(ch),
        }
        index += 1;
    }
    out
}

pub fn escaped_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for ch in text.chars() {
        match ch {
            '\\' => out.push_str("\\textbackslash "),
            '^' => out.push_str("\\textasciicircum "),
            '~' => out.push_str("\\textasciitilde "),
            '$' | '%' | '&' | '#' | '_' | '{' | '}' => out.extend(['\\', ch]),
            _ => out.push(ch),
        }
    }
    out
}

pub fn without_nested_small_fractions(tex: &str) -> String {
    let mut out = String::with_capacity(tex.len());
    let mut depth = 0i32;
    let mut roots = Vec::new();
    let mut opens_a_root = false;
    let mut at = 0;
    while let Some(ch) = tex[at..].chars().next() {
        let rest = &tex[at..];
        let length = command_length(rest).max(ch.len_utf8());
        match &rest[..length] {
            "{" | "\\begin" => {
                if std::mem::take(&mut opens_a_root) {
                    roots.push(depth);
                }
                depth += 1;
            }
            "}" | "\\end" => {
                depth -= 1;
                roots.pop_if(|root| *root == depth);
            }
            "\\sqrt" => opens_a_root = true,
            _ => {}
        }
        match &rest[..length] {
            SMALL_FRACTION if depth > roots.len() as i32 => out.push_str(FRACTION),
            piece => out.push_str(piece),
        }
        at += length;
    }
    out
}

pub fn with_plain_fractions(tex: &str) -> String {
    tex.replace(SMALL_FRACTION, FRACTION)
}

const SMALL_FRACTION: &str = "\\tfrac";
const FRACTION: &str = "\\frac";

pub fn tex_accent(mark: char) -> Option<&'static str> {
    Some(match mark {
        '\u{0300}' => "\\grave",
        '\u{0301}' => "\\acute",
        '\u{0302}' => "\\hat",
        '\u{0303}' => "\\tilde",
        '\u{0304}' | '\u{0305}' => "\\bar",
        '\u{0306}' => "\\breve",
        '\u{0307}' => "\\dot",
        '\u{0308}' => "\\ddot",
        '\u{030A}' => "\\mathring",
        '\u{030C}' => "\\check",
        '\u{20D7}' => "\\vec",
        _ => return None,
    })
}

pub fn raised_digit(ch: char) -> Option<char> {
    let value = "\u{2070}\u{00B9}\u{00B2}\u{00B3}\u{2074}\u{2075}\u{2076}\u{2077}\u{2078}\u{2079}"
        .chars()
        .position(|digit| digit == ch)?;
    char::from_digit(value as u32, 10)
}

fn three_dots(chars: &[char]) -> Option<&'static str> {
    match chars {
        ['.', '.', '.', ..] => Some("\\ldots "),
        [first @ ('\u{00B7}' | '\u{22C5}'), second, third, ..]
            if first == second && second == third =>
        {
            Some("\\cdots ")
        }
        _ => None,
    }
}

pub fn tex_char(ch: char) -> Option<String> {
    math_letter_latex(ch)
        .or_else(|| tex_symbol(ch).map(str::to_string))
        .or_else(|| styled_letter_tex(ch))
}

pub fn tex_symbol(ch: char) -> Option<&'static str> {
    let row = SYMBOLS.binary_search_by_key(&ch, |&(sign, _)| sign).ok()?;
    Some(SYMBOLS[row].1)
}

pub fn is_relation(ch: char) -> bool {
    matches!(ch,
        '=' | '<' | '>' | '\u{2190}'..='\u{21FF}' | '\u{2208}'..='\u{220D}' | '\u{221D}'
        | '\u{2223}' | '\u{2224}' | '\u{2226}' | '\u{2236}'..='\u{2237}' | '\u{223C}'..='\u{228B}'
        | '\u{228F}'..='\u{2292}' | '\u{22A2}' | '\u{22A3}' | '\u{22A5}'..='\u{22B8}'
        | '\u{22C8}'..='\u{22CD}' | '\u{22D0}'..='\u{22ED}' | '\u{27F5}'..='\u{27FF}'
        | '\u{2900}'..='\u{297F}' | '\u{2A7D}'..='\u{2AFF}')
}

pub fn is_binary_operator(ch: char) -> bool {
    matches!(ch,
        '+' | '\u{2212}' | '\u{00B1}' | '\u{2213}' | '\u{00D7}' | '\u{00F7}' | '\u{00B7}'
        | '\u{22C5}' | '\u{2216}'..='\u{2219}' | '\u{2227}'..='\u{222A}' | '\u{2240}'
        | '\u{228C}'..='\u{228E}' | '\u{2293}'..='\u{22A1}' | '\u{22C4}' | '\u{22C6}'
        | '\u{22C7}' | '\u{22CE}' | '\u{22CF}' | '\u{2A3F}')
}

pub fn first_relation(tex: &str) -> Option<usize> {
    let mut depth = 0i32;
    let mut at = 0;
    while let Some(ch) = tex[at..].chars().next() {
        let rest = &tex[at..];
        let token = &rest[..command_length(rest).max(ch.len_utf8())];
        let is_a_relation = || {
            let is_a_command = token.starts_with('\\');
            let sign = sign_of(token).or_else(|| first_sign(rest).filter(|_| is_a_command));
            sign.is_some_and(is_relation) || rest.starts_with(":=")
        };
        if depth == 0 && is_a_relation() {
            return Some(at);
        }
        match token {
            "{" | "(" | "[" | "\\{" | "\\begin" | "\\langle" => depth += 1,
            "}" | ")" | "]" | "\\}" | "\\end" | "\\rangle" => depth -= 1,
            _ => {}
        }
        at += token.len();
    }
    None
}

pub fn first_sign(tex: &str) -> Option<char> {
    let mut tex = tex.trim_start();
    while let Some(sign) = sign_under_a_label(tex) {
        tex = sign.trim_start();
    }
    let first = tex.chars().next()?;
    sign_of(&tex[..command_length(tex).max(first.len_utf8())])
}

fn sign_under_a_label(tex: &str) -> Option<&str> {
    let labelled = ["\\overset{", "\\underset{"]
        .iter()
        .find_map(|command| tex.strip_prefix(command))?;
    let mut depth = 1;
    let end = labelled.find(|ch| {
        depth += i32::from(ch == '{') - i32::from(ch == '}');
        depth == 0
    })?;
    labelled[end + 1..].strip_prefix('{')
}

pub fn last_sign(tex: &str) -> Option<(usize, char)> {
    let tex = tex.trim_end();
    let command = tex
        .rfind('\\')
        .filter(|&at| at + command_length(&tex[at..]) == tex.len());
    let at = command.or_else(|| Some(tex.char_indices().next_back()?.0))?;
    Some((at, sign_of(&tex[at..])?))
}

fn sign_of(token: &str) -> Option<char> {
    static SIGNS: LazyLock<HashMap<&str, char>> = LazyLock::new(|| {
        let joins_operands = |sign: char| is_relation(sign) || is_binary_operator(sign);
        let mut signs = HashMap::with_capacity(SYMBOLS.len());
        for &(sign, tex) in &SYMBOLS {
            let kept = signs.entry(tex).or_insert(sign);
            if joins_operands(sign) || !joins_operands(*kept) {
                *kept = sign;
            }
        }
        signs
    });
    let letter = || token.chars().next().filter(|&ch| ch != '\\');
    SIGNS.get(token).copied().or_else(letter)
}

pub fn letters_shown(tex: &str) -> String {
    let mut shown = String::with_capacity(tex.len());
    let mut at = 0;
    while let Some(ch) = tex[at..].chars().next() {
        let rest = &tex[at..];
        let token = &rest[..command_length(rest).max(ch.len_utf8())];
        at += token.len();
        let name = token.strip_prefix('\\');
        if let Some(sign) = sign_of(token) {
            shown.push(sign);
        } else if let Some(operator) = name.filter(|name| OPERATOR_NAMES.contains(name)) {
            shown.push_str(operator);
        } else if matches!(name, Some("begin" | "end")) {
            at += tex[at..].find('}').map_or(0, |end| end + 1);
        }
    }
    shown
}

pub const OPERATOR_NAMES: [&str; 37] = [
    "sin", "cos", "tan", "cot", "sec", "csc", "sinh", "cosh", "tanh", "coth", "arcsin", "arccos",
    "arctan", "log", "ln", "lg", "exp", "lim", "liminf", "limsup", "max", "min", "sup", "inf",
    "arg", "det", "dim", "ker", "deg", "gcd", "hom", "Pr", "mod", "bmod", "Re", "Im", "tr",
];

fn command_length(tex: &str) -> usize {
    let Some(name) = tex.strip_prefix('\\') else {
        return 0;
    };
    let letters = name.bytes().take_while(u8::is_ascii_alphabetic).count();
    match letters {
        0 => 1 + name.chars().next().map_or(0, char::len_utf8),
        letters => 1 + letters,
    }
}

const SYMBOLS: [(char, &str); 428] = [
    ('#', "\\#"),
    ('$', "\\$"),
    ('%', "\\%"),
    ('&', "\\&"),
    ('\\', "\\setminus"),
    ('^', "\\hat{}"),
    ('_', "\\_"),
    ('{', "\\{"),
    ('}', "\\}"),
    ('~', "\\sim"),
    ('\u{00AC}', "\\neg"),
    ('\u{00B1}', "\\pm"),
    ('\u{00B5}', "\\mu"),
    ('\u{00B7}', "\\cdot"),
    ('\u{00D7}', "\\times"),
    ('\u{00D8}', "\\emptyset"),
    ('\u{00F7}', "\\div"),
    ('\u{0131}', "\\imath"),
    ('\u{01EB}', "\\epsilon"),
    ('\u{0237}', "\\jmath"),
    ('\u{0338}', "\\not"),
    ('\u{0393}', "\\Gamma"),
    ('\u{0394}', "\\Delta"),
    ('\u{0398}', "\\Theta"),
    ('\u{039B}', "\\Lambda"),
    ('\u{039E}', "\\Xi"),
    ('\u{03A0}', "\\Pi"),
    ('\u{03A3}', "\\Sigma"),
    ('\u{03A5}', "\\Upsilon"),
    ('\u{03A6}', "\\Phi"),
    ('\u{03A8}', "\\Psi"),
    ('\u{03A9}', "\\Omega"),
    ('\u{03B1}', "\\alpha"),
    ('\u{03B2}', "\\beta"),
    ('\u{03B3}', "\\gamma"),
    ('\u{03B4}', "\\delta"),
    ('\u{03B5}', "\\varepsilon"),
    ('\u{03B6}', "\\zeta"),
    ('\u{03B7}', "\\eta"),
    ('\u{03B8}', "\\theta"),
    ('\u{03B9}', "\\iota"),
    ('\u{03BA}', "\\kappa"),
    ('\u{03BB}', "\\lambda"),
    ('\u{03BC}', "\\mu"),
    ('\u{03BD}', "\\nu"),
    ('\u{03BE}', "\\xi"),
    ('\u{03C0}', "\\pi"),
    ('\u{03C1}', "\\rho"),
    ('\u{03C2}', "\\varsigma"),
    ('\u{03C3}', "\\sigma"),
    ('\u{03C4}', "\\tau"),
    ('\u{03C5}', "\\upsilon"),
    ('\u{03C6}', "\\varphi"),
    ('\u{03C7}', "\\chi"),
    ('\u{03C8}', "\\psi"),
    ('\u{03C9}', "\\omega"),
    ('\u{03D1}', "\\vartheta"),
    ('\u{03D2}', "\\Upsilon"),
    ('\u{03D5}', "\\phi"),
    ('\u{03D6}', "\\varpi"),
    ('\u{03F0}', "\\varkappa"),
    ('\u{03F1}', "\\varrho"),
    ('\u{03F5}', "\\epsilon"),
    ('\u{2016}', "\\|"),
    ('\u{2020}', "\\dagger"),
    ('\u{2021}', "\\ddagger"),
    ('\u{2022}', "\\bullet"),
    ('\u{2026}', "\\ldots"),
    ('\u{2032}', "'"),
    ('\u{2033}', "''"),
    ('\u{2034}', "'''"),
    ('\u{210F}', "\\hbar"),
    ('\u{2111}', "\\Im"),
    ('\u{2113}', "\\ell"),
    ('\u{2118}', "\\wp"),
    ('\u{211C}', "\\Re"),
    ('\u{2126}', "\\Omega"),
    ('\u{2127}', "\\mho"),
    ('\u{2132}', "\\Finv"),
    ('\u{2135}', "\\aleph"),
    ('\u{2136}', "\\beth"),
    ('\u{2137}', "\\gimel"),
    ('\u{2138}', "\\daleth"),
    ('\u{2141}', "\\Game"),
    ('\u{2190}', "\\leftarrow"),
    ('\u{2191}', "\\uparrow"),
    ('\u{2192}', "\\rightarrow"),
    ('\u{2193}', "\\downarrow"),
    ('\u{2194}', "\\leftrightarrow"),
    ('\u{2195}', "\\updownarrow"),
    ('\u{2196}', "\\nwarrow"),
    ('\u{2197}', "\\nearrow"),
    ('\u{2198}', "\\searrow"),
    ('\u{2199}', "\\swarrow"),
    ('\u{219A}', "\\nleftarrow"),
    ('\u{219B}', "\\nrightarrow"),
    ('\u{219E}', "\\twoheadleftarrow"),
    ('\u{21A0}', "\\twoheadrightarrow"),
    ('\u{21A2}', "\\leftarrowtail"),
    ('\u{21A3}', "\\rightarrowtail"),
    ('\u{21A6}', "\\mapsto"),
    ('\u{21A9}', "\\hookleftarrow"),
    ('\u{21AA}', "\\hookrightarrow"),
    ('\u{21AB}', "\\looparrowleft"),
    ('\u{21AC}', "\\looparrowright"),
    ('\u{21AD}', "\\leftrightsquigarrow"),
    ('\u{21AE}', "\\nleftrightarrow"),
    ('\u{21B0}', "\\Lsh"),
    ('\u{21B1}', "\\Rsh"),
    ('\u{21B6}', "\\curvearrowleft"),
    ('\u{21B7}', "\\curvearrowright"),
    ('\u{21BA}', "\\circlearrowleft"),
    ('\u{21BB}', "\\circlearrowright"),
    ('\u{21BC}', "\\leftharpoonup"),
    ('\u{21BD}', "\\leftharpoondown"),
    ('\u{21BE}', "\\upharpoonright"),
    ('\u{21BF}', "\\upharpoonleft"),
    ('\u{21C0}', "\\rightharpoonup"),
    ('\u{21C1}', "\\rightharpoondown"),
    ('\u{21C2}', "\\downharpoonright"),
    ('\u{21C3}', "\\downharpoonleft"),
    ('\u{21C4}', "\\rightleftarrows"),
    ('\u{21C6}', "\\leftrightarrows"),
    ('\u{21C7}', "\\leftleftarrows"),
    ('\u{21C8}', "\\upuparrows"),
    ('\u{21C9}', "\\rightrightarrows"),
    ('\u{21CA}', "\\downdownarrows"),
    ('\u{21CB}', "\\leftrightharpoons"),
    ('\u{21CC}', "\\rightleftharpoons"),
    ('\u{21CD}', "\\nLeftarrow"),
    ('\u{21CE}', "\\nLeftrightarrow"),
    ('\u{21CF}', "\\nRightarrow"),
    ('\u{21D0}', "\\Leftarrow"),
    ('\u{21D1}', "\\Uparrow"),
    ('\u{21D2}', "\\Rightarrow"),
    ('\u{21D3}', "\\Downarrow"),
    ('\u{21D4}', "\\Leftrightarrow"),
    ('\u{21D5}', "\\Updownarrow"),
    ('\u{21DA}', "\\Lleftarrow"),
    ('\u{21DB}', "\\Rrightarrow"),
    ('\u{21DD}', "\\leadsto"),
    ('\u{21E0}', "\\dashleftarrow"),
    ('\u{21E2}', "\\dashrightarrow"),
    ('\u{2200}', "\\forall"),
    ('\u{2201}', "\\complement"),
    ('\u{2202}', "\\partial"),
    ('\u{2203}', "\\exists"),
    ('\u{2204}', "\\nexists"),
    ('\u{2205}', "\\emptyset"),
    ('\u{2206}', "\\Delta"),
    ('\u{2207}', "\\nabla"),
    ('\u{2208}', "\\in"),
    ('\u{2209}', "\\notin"),
    ('\u{220B}', "\\ni"),
    ('\u{220F}', "\\prod"),
    ('\u{2210}', "\\coprod"),
    ('\u{2211}', "\\sum"),
    ('\u{2212}', "-"),
    ('\u{2213}', "\\mp"),
    ('\u{2214}', "\\dotplus"),
    ('\u{2215}', "/"),
    ('\u{2216}', "\\setminus"),
    ('\u{2217}', "*"),
    ('\u{2218}', "\\circ"),
    ('\u{2219}', "\\bullet"),
    ('\u{221A}', "\\surd"),
    ('\u{221D}', "\\propto"),
    ('\u{221E}', "\\infty"),
    ('\u{2220}', "\\angle"),
    ('\u{2221}', "\\measuredangle"),
    ('\u{2222}', "\\sphericalangle"),
    ('\u{2223}', "\\mid"),
    ('\u{2224}', "\\nmid"),
    ('\u{2225}', "\\|"),
    ('\u{2226}', "\\nparallel"),
    ('\u{2227}', "\\wedge"),
    ('\u{2228}', "\\vee"),
    ('\u{2229}', "\\cap"),
    ('\u{222A}', "\\cup"),
    ('\u{222B}', "\\int"),
    ('\u{222C}', "\\iint"),
    ('\u{222D}', "\\iiint"),
    ('\u{222E}', "\\oint"),
    ('\u{222F}', "\\oiint"),
    ('\u{2230}', "\\oiiint"),
    ('\u{2234}', "\\therefore"),
    ('\u{2235}', "\\because"),
    ('\u{223C}', "\\sim"),
    ('\u{223D}', "\\backsim"),
    ('\u{2240}', "\\wr"),
    ('\u{2241}', "\\nsim"),
    ('\u{2242}', "\\eqsim"),
    ('\u{2243}', "\\simeq"),
    ('\u{2245}', "\\cong"),
    ('\u{2247}', "\\ncong"),
    ('\u{2248}', "\\approx"),
    ('\u{224A}', "\\approxeq"),
    ('\u{224D}', "\\asymp"),
    ('\u{224E}', "\\Bumpeq"),
    ('\u{224F}', "\\bumpeq"),
    ('\u{2250}', "\\doteq"),
    ('\u{2251}', "\\doteqdot"),
    ('\u{2252}', "\\fallingdotseq"),
    ('\u{2253}', "\\risingdotseq"),
    ('\u{2254}', ":="),
    ('\u{2256}', "\\eqcirc"),
    ('\u{2257}', "\\circeq"),
    ('\u{225C}', "\\triangleq"),
    ('\u{2260}', "\\neq"),
    ('\u{2261}', "\\equiv"),
    ('\u{2264}', "\\leq"),
    ('\u{2265}', "\\geq"),
    ('\u{2266}', "\\leqq"),
    ('\u{2267}', "\\geqq"),
    ('\u{2268}', "\\lneqq"),
    ('\u{2269}', "\\gneqq"),
    ('\u{226A}', "\\ll"),
    ('\u{226B}', "\\gg"),
    ('\u{226C}', "\\between"),
    ('\u{226E}', "\\nless"),
    ('\u{226F}', "\\ngtr"),
    ('\u{2270}', "\\nleq"),
    ('\u{2271}', "\\ngeq"),
    ('\u{2272}', "\\lesssim"),
    ('\u{2273}', "\\gtrsim"),
    ('\u{2276}', "\\lessgtr"),
    ('\u{2277}', "\\gtrless"),
    ('\u{227A}', "\\prec"),
    ('\u{227B}', "\\succ"),
    ('\u{227C}', "\\preceq"),
    ('\u{227D}', "\\succeq"),
    ('\u{227E}', "\\precsim"),
    ('\u{227F}', "\\succsim"),
    ('\u{2280}', "\\nprec"),
    ('\u{2281}', "\\nsucc"),
    ('\u{2282}', "\\subset"),
    ('\u{2283}', "\\supset"),
    ('\u{2286}', "\\subseteq"),
    ('\u{2287}', "\\supseteq"),
    ('\u{2288}', "\\nsubseteq"),
    ('\u{2289}', "\\nsupseteq"),
    ('\u{228A}', "\\subsetneq"),
    ('\u{228B}', "\\supsetneq"),
    ('\u{228E}', "\\uplus"),
    ('\u{228F}', "\\sqsubset"),
    ('\u{2290}', "\\sqsupset"),
    ('\u{2291}', "\\sqsubseteq"),
    ('\u{2292}', "\\sqsupseteq"),
    ('\u{2293}', "\\sqcap"),
    ('\u{2294}', "\\sqcup"),
    ('\u{2295}', "\\oplus"),
    ('\u{2296}', "\\ominus"),
    ('\u{2297}', "\\otimes"),
    ('\u{2298}', "\\oslash"),
    ('\u{2299}', "\\odot"),
    ('\u{229A}', "\\circledcirc"),
    ('\u{229B}', "\\circledast"),
    ('\u{229D}', "\\circleddash"),
    ('\u{229E}', "\\boxplus"),
    ('\u{229F}', "\\boxminus"),
    ('\u{22A0}', "\\boxtimes"),
    ('\u{22A1}', "\\boxdot"),
    ('\u{22A2}', "\\vdash"),
    ('\u{22A3}', "\\dashv"),
    ('\u{22A4}', "\\top"),
    ('\u{22A5}', "\\perp"),
    ('\u{22A8}', "\\models"),
    ('\u{22A9}', "\\Vdash"),
    ('\u{22AA}', "\\Vvdash"),
    ('\u{22AC}', "\\nvdash"),
    ('\u{22AD}', "\\nvDash"),
    ('\u{22AE}', "\\nVdash"),
    ('\u{22AF}', "\\nVDash"),
    ('\u{22B2}', "\\lhd"),
    ('\u{22B3}', "\\rhd"),
    ('\u{22B4}', "\\unlhd"),
    ('\u{22B5}', "\\unrhd"),
    ('\u{22B8}', "\\multimap"),
    ('\u{22BA}', "\\intercal"),
    ('\u{22BB}', "\\veebar"),
    ('\u{22BC}', "\\barwedge"),
    ('\u{22C0}', "\\bigwedge"),
    ('\u{22C1}', "\\bigvee"),
    ('\u{22C2}', "\\bigcap"),
    ('\u{22C3}', "\\bigcup"),
    ('\u{22C4}', "\\diamond"),
    ('\u{22C5}', "\\cdot"),
    ('\u{22C6}', "\\star"),
    ('\u{22C7}', "\\divideontimes"),
    ('\u{22C8}', "\\bowtie"),
    ('\u{22C9}', "\\ltimes"),
    ('\u{22CA}', "\\rtimes"),
    ('\u{22CB}', "\\leftthreetimes"),
    ('\u{22CC}', "\\rightthreetimes"),
    ('\u{22CD}', "\\backsimeq"),
    ('\u{22CE}', "\\curlyvee"),
    ('\u{22CF}', "\\curlywedge"),
    ('\u{22D0}', "\\Subset"),
    ('\u{22D1}', "\\Supset"),
    ('\u{22D2}', "\\Cap"),
    ('\u{22D3}', "\\Cup"),
    ('\u{22D4}', "\\pitchfork"),
    ('\u{22D6}', "\\lessdot"),
    ('\u{22D7}', "\\gtrdot"),
    ('\u{22D8}', "\\lll"),
    ('\u{22D9}', "\\ggg"),
    ('\u{22DA}', "\\lesseqgtr"),
    ('\u{22DB}', "\\gtreqless"),
    ('\u{22DE}', "\\curlyeqprec"),
    ('\u{22DF}', "\\curlyeqsucc"),
    ('\u{22E0}', "\\npreceq"),
    ('\u{22E1}', "\\nsucceq"),
    ('\u{22E6}', "\\lnsim"),
    ('\u{22E7}', "\\gnsim"),
    ('\u{22E8}', "\\precnsim"),
    ('\u{22E9}', "\\succnsim"),
    ('\u{22EA}', "\\ntriangleleft"),
    ('\u{22EB}', "\\ntriangleright"),
    ('\u{22EC}', "\\ntrianglelefteq"),
    ('\u{22ED}', "\\ntrianglerighteq"),
    ('\u{22EE}', "\\vdots"),
    ('\u{22EF}', "\\cdots"),
    ('\u{22F1}', "\\ddots"),
    ('\u{2306}', "\\doublebarwedge"),
    ('\u{2308}', "\\lceil"),
    ('\u{2309}', "\\rceil"),
    ('\u{230A}', "\\lfloor"),
    ('\u{230B}', "\\rfloor"),
    ('\u{231C}', "\\ulcorner"),
    ('\u{231D}', "\\urcorner"),
    ('\u{231E}', "\\llcorner"),
    ('\u{231F}', "\\lrcorner"),
    ('\u{2322}', "\\frown"),
    ('\u{2323}', "\\smile"),
    ('\u{2329}', "\\langle"),
    ('\u{232A}', "\\rangle"),
    ('\u{24C8}', "\\circledS"),
    ('\u{25A0}', "\\blacksquare"),
    ('\u{25A1}', "\\square"),
    ('\u{25AA}', "\\centerdot"),
    ('\u{25B2}', "\\blacktriangle"),
    ('\u{25B3}', "\\triangle"),
    ('\u{25B6}', "\\blacktriangleright"),
    ('\u{25B7}', "\\triangleright"),
    ('\u{25BC}', "\\blacktriangledown"),
    ('\u{25BD}', "\\triangledown"),
    ('\u{25C0}', "\\blacktriangleleft"),
    ('\u{25C1}', "\\triangleleft"),
    ('\u{25C7}', "\\Diamond"),
    ('\u{25CA}', "\\lozenge"),
    ('\u{25CB}', "\\circ"),
    ('\u{25E6}', "\\circ"),
    ('\u{25EF}', "\\bigcirc"),
    ('\u{2605}', "\\bigstar"),
    ('\u{2660}', "\\spadesuit"),
    ('\u{2661}', "\\heartsuit"),
    ('\u{2662}', "\\diamondsuit"),
    ('\u{2663}', "\\clubsuit"),
    ('\u{266D}', "\\flat"),
    ('\u{266E}', "\\natural"),
    ('\u{266F}', "\\sharp"),
    ('\u{2713}', "\\checkmark"),
    ('\u{2720}', "\\maltese"),
    ('\u{2758}', "|"),
    ('\u{27E6}', "[\\!["),
    ('\u{27E7}', "]\\!]"),
    ('\u{27E8}', "\\langle"),
    ('\u{27E9}', "\\rangle"),
    ('\u{27F5}', "\\longleftarrow"),
    ('\u{27F6}', "\\longrightarrow"),
    ('\u{27F7}', "\\longleftrightarrow"),
    ('\u{27F8}', "\\Longleftarrow"),
    ('\u{27F9}', "\\Longrightarrow"),
    ('\u{27FA}', "\\Longleftrightarrow"),
    ('\u{27FC}', "\\longmapsto"),
    ('\u{29EB}', "\\blacklozenge"),
    ('\u{2A00}', "\\bigodot"),
    ('\u{2A01}', "\\bigoplus"),
    ('\u{2A02}', "\\bigotimes"),
    ('\u{2A04}', "\\biguplus"),
    ('\u{2A06}', "\\bigsqcup"),
    ('\u{2A0C}', "\\iiiint"),
    ('\u{2A3F}', "\\amalg"),
    ('\u{2A7D}', "\\leqslant"),
    ('\u{2A7E}', "\\geqslant"),
    ('\u{2A85}', "\\lessapprox"),
    ('\u{2A86}', "\\gtrapprox"),
    ('\u{2A87}', "\\lneq"),
    ('\u{2A88}', "\\gneq"),
    ('\u{2A89}', "\\lnapprox"),
    ('\u{2A8A}', "\\gnapprox"),
    ('\u{2A8B}', "\\lesseqqgtr"),
    ('\u{2A8C}', "\\gtreqqless"),
    ('\u{2A95}', "\\eqslantless"),
    ('\u{2A96}', "\\eqslantgtr"),
    ('\u{2AAF}', "\\preceq"),
    ('\u{2AB0}', "\\succeq"),
    ('\u{2AB5}', "\\precneqq"),
    ('\u{2AB6}', "\\succneqq"),
    ('\u{2AB7}', "\\precapprox"),
    ('\u{2AB8}', "\\succapprox"),
    ('\u{2AB9}', "\\precnapprox"),
    ('\u{2ABA}', "\\succnapprox"),
    ('\u{2AC5}', "\\subseteqq"),
    ('\u{2AC6}', "\\supseteqq"),
    ('\u{2ACB}', "\\subsetneqq"),
    ('\u{2ACC}', "\\supsetneqq"),
    ('\u{F8E5}', ""),
    ('\u{F8EB}', "("),
    ('\u{F8EC}', ""),
    ('\u{F8ED}', ""),
    ('\u{F8EE}', "["),
    ('\u{F8EF}', ""),
    ('\u{F8F0}', ""),
    ('\u{F8F1}', "\\{"),
    ('\u{F8F2}', ""),
    ('\u{F8F3}', ""),
    ('\u{F8F4}', ""),
    ('\u{F8F5}', ""),
    ('\u{F8F6}', ")"),
    ('\u{F8F7}', ""),
    ('\u{F8F8}', ""),
    ('\u{F8F9}', "]"),
    ('\u{F8FA}', ""),
    ('\u{F8FB}', ""),
    ('\u{F8FC}', "\\}"),
    ('\u{F8FD}', ""),
    ('\u{F8FE}', ""),
];

fn styled_letter_tex(ch: char) -> Option<String> {
    let code = ch as u32;
    let latin = |offset: u32, first: u8| char::from(first + (offset % 26) as u8);
    let greek = |offset: u32| -> Option<String> {
        let upper = GREEK_UPPER.len() as u32;
        let tex = match offset {
            offset if offset < upper => GREEK_UPPER[offset as usize],
            offset if offset == upper => "\\nabla",
            offset => GREEK_LOWER.get((offset - upper - 1) as usize)?,
        };
        Some(tex.to_string())
    };
    match code {
        0x1D400..=0x1D433 => {
            let offset = code - 0x1D400;
            let first = if offset < 26 { b'A' } else { b'a' };
            Some(format!("\\mathbf{{{}}}", latin(offset, first)))
        }
        0x1D434..=0x1D467 => {
            let offset = code - 0x1D434;
            Some(latin(offset, if offset < 26 { b'A' } else { b'a' }).to_string())
        }
        0x1D468..=0x1D49B => {
            let offset = code - 0x1D468;
            let first = if offset < 26 { b'A' } else { b'a' };
            Some(format!("\\boldsymbol{{{}}}", latin(offset, first)))
        }
        0x1D5A0..=0x1D5D3 => {
            let offset = code - 0x1D5A0;
            let first = if offset < 26 { b'A' } else { b'a' };
            Some(format!("\\mathsf{{{}}}", latin(offset, first)))
        }
        0x1D670..=0x1D6A3 => {
            let offset = code - 0x1D670;
            let first = if offset < 26 { b'A' } else { b'a' };
            Some(format!("\\mathtt{{{}}}", latin(offset, first)))
        }
        0x1D6A8..=0x1D6E1 => greek(code - 0x1D6A8).map(|tex| format!("\\boldsymbol{{{tex}}}")),
        0x1D6E2..=0x1D71B => greek(code - 0x1D6E2),
        0x1D71C..=0x1D755 => greek(code - 0x1D71C).map(|tex| format!("\\boldsymbol{{{tex}}}")),
        0x1D7CE..=0x1D7FF => Some(char::from(b'0' + ((code - 0x1D7CE) % 10) as u8).to_string()),
        _ => None,
    }
}

const GREEK_UPPER: [&str; 25] = [
    "A",
    "B",
    "\\Gamma",
    "\\Delta",
    "E",
    "Z",
    "H",
    "\\Theta",
    "I",
    "K",
    "\\Lambda",
    "M",
    "N",
    "\\Xi",
    "O",
    "\\Pi",
    "P",
    "\\Theta",
    "\\Sigma",
    "T",
    "\\Upsilon",
    "\\Phi",
    "X",
    "\\Psi",
    "\\Omega",
];

const GREEK_LOWER: [&str; 32] = [
    "\\alpha",
    "\\beta",
    "\\gamma",
    "\\delta",
    "\\varepsilon",
    "\\zeta",
    "\\eta",
    "\\theta",
    "\\iota",
    "\\kappa",
    "\\lambda",
    "\\mu",
    "\\nu",
    "\\xi",
    "o",
    "\\pi",
    "\\rho",
    "\\varsigma",
    "\\sigma",
    "\\tau",
    "\\upsilon",
    "\\varphi",
    "\\chi",
    "\\psi",
    "\\omega",
    "\\partial",
    "\\epsilon",
    "\\vartheta",
    "\\varkappa",
    "\\phi",
    "\\varrho",
    "\\varpi",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn greek_of_the_tex_fonts_keeps_its_variants() {
        assert_eq!(tex_of_text("\u{03D5}\u{03C6}"), "\\phi \\varphi ");
        assert_eq!(
            tex_of_text("\u{03B5}\u{03F5}\u{01EB}"),
            "\\varepsilon \\epsilon \\epsilon "
        );
        assert_eq!(tex_of_text("\u{00B5}\u{2206}"), "\\mu \\Delta ");
    }

    #[test]
    fn every_sign_is_found_in_the_table() {
        for pair in SYMBOLS.windows(2) {
            assert!(pair[0].0 < pair[1].0, "{pair:?}");
        }
        for (sign, tex) in SYMBOLS {
            assert_eq!(tex_symbol(sign), Some(tex));
        }
    }

    #[test]
    fn the_first_relation_stands_outside_every_bracket() {
        for (tex, relation) in [
            ("P(X=x)=p", Some(6)),
            ("\\{x=1\\}\\leq S", Some(7)),
            ("\\frac{a=b}{c}:=d", Some(13)),
            ("X\\sim N", Some(1)),
            ("\\|x\\|\\leq 1", Some(5)),
            ("x\\overset{(a)}{=}y", Some(1)),
            ("\\overset{a}{x}y", None),
            ("a+b", None),
        ] {
            assert_eq!(first_relation(tex), relation, "{tex}");
        }
    }

    #[test]
    fn the_signs_at_the_ends_of_a_formula_are_named() {
        for (tex, first, last) in [
            ("-x+", '\u{2212}', (2, '+')),
            ("\\leq x\\in ", '\u{2264}', (6, '\u{2208}')),
            ("x^{*}", 'x', (4, '}')),
            ("\\|x\\|", '\u{2225}', (3, '\u{2225}')),
            ("*", '\u{2217}', (0, '\u{2217}')),
            ("g\\circ", 'g', (1, '\u{2218}')),
            ("\\overset{(a_{1})}{\\leq}x", '\u{2264}', (23, 'x')),
        ] {
            assert_eq!(first_sign(tex), Some(first), "{tex}");
            assert_eq!(last_sign(tex), Some(last), "{tex}");
        }
        assert_eq!((first_sign(" "), last_sign("")), (None, None));
    }

    #[test]
    fn the_letters_a_formula_shows_are_read_without_its_commands() {
        let shown = |tex| {
            letters_shown(tex)
                .chars()
                .filter(|ch| ch.is_alphanumeric())
                .collect::<String>()
        };
        assert_eq!(shown("\\hat{x}_{i}^{2}+\\alpha"), "xi2\u{3B1}");
        assert_eq!(shown("\\max\\mathrm{rate}\\,\\Re z"), "maxrate\u{211C}z");
        assert_eq!(
            shown("\\begin{cases}a&\\text{if }b\\\\0\\end{cases}"),
            "aifb0"
        );
    }

    #[test]
    fn accents_and_raised_digits_become_commands() {
        assert_eq!(tex_of_text("p\u{302},q\u{302}"), "\\hat{p},\\hat{q}");
        assert_eq!(tex_of_text("x\u{B9}\u{2070}"), "x^{10}");
    }

    #[test]
    fn braces_and_dots_read_as_printed() {
        assert_eq!(tex_of_text("{1,...,n}"), "\\{1,\\ldots ,n\\}");
        assert_eq!(tex_of_text("1,\u{00B7}\u{00B7}\u{00B7},n"), "1,\\cdots ,n");
    }

    #[test]
    fn a_small_fraction_is_named_only_where_it_would_not_be_small_by_itself() {
        for (tex, wanted) in [
            ("\\tfrac{1}{2}x", "\\tfrac{1}{2}x"),
            ("e^{\\tfrac{1}{2}}", "e^{\\frac{1}{2}}"),
            ("\\sqrt{\\tfrac{1}{2}}", "\\sqrt{\\tfrac{1}{2}}"),
            (
                "\\sqrt{x}^{\\tfrac{1}{2}}+\\tfrac{a}{b}",
                "\\sqrt{x}^{\\frac{1}{2}}+\\tfrac{a}{b}",
            ),
            (
                "\\begin{cases}\\tfrac{1}{2}\\end{cases}",
                "\\begin{cases}\\frac{1}{2}\\end{cases}",
            ),
        ] {
            assert_eq!(without_nested_small_fractions(tex), wanted);
        }
        assert_eq!(with_plain_fractions("\\tfrac{1}{2}"), "\\frac{1}{2}");
    }

    #[test]
    fn words_keep_the_signs_that_mean_something_to_tex() {
        assert_eq!(
            escaped_text("5% of a_b {c} \\ d^e ~f"),
            "5\\% of a\\_b \\{c\\} \\textbackslash  d\\textasciicircum e \\textasciitilde f"
        );
    }

    #[test]
    fn letters_of_the_math_alphabets_take_their_styles() {
        assert_eq!(
            tex_of_text("\u{1D400}\u{1D44E}\u{1D6FC}"),
            "\\mathbf{A}a\\alpha "
        );
    }
}
