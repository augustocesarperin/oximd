use super::{CODE_OPERATOR_RE, CODE_PROMPT_RE, starts_with_code_keyword};
use oximd_core::{StructuredLineRecord, StructuredSpanRecord, starts_with_list_marker};

pub fn is_logic_clause(text: &str) -> bool {
    use regex::Regex;
    use std::sync::LazyLock;
    static CLAUSE: LazyLock<Regex> = LazyLock::new(|| {
        let atom = r"[a-z][A-Za-z_0-9]*(?:\(\s*[A-Za-z_0-9]+(?:\s*,\s*[A-Za-z_0-9]+)*\s*\))?";
        let term = format!(r"(?:not\s+)?{atom}");
        let rule = format!(r"{atom}\s*:[−-]\s*{term}(?:\s*,\s*{term})*\.");
        let fact = format!(r"(?:0(?:\.\d+)?|1(?:\.0+)?)\s*::\s*{atom}\.");
        Regex::new(&format!(r"^(?:{rule}|{fact}(?:\s+{fact})*)$")).unwrap()
    });
    let line = text.trim();
    line.ends_with('.') && line.contains(':') && CLAUSE.is_match(line)
}

pub fn line_monospace_ratio(line: &StructuredLineRecord) -> f64 {
    let mut mono_chars = 0usize;
    let mut total_chars = 0usize;
    for span in &line.spans {
        let count = span.text.chars().count();
        if count == 0 {
            continue;
        }
        total_chars += count;
        if span.is_monospace {
            mono_chars += count;
        }
    }
    if total_chars == 0 {
        0.0
    } else {
        mono_chars as f64 / total_chars as f64
    }
}

pub(crate) fn is_address(text: &str) -> bool {
    super::URL_RE
        .find(text)
        .is_some_and(|m| m.start() == 0 && m.end() == text.len())
}

pub fn is_web_reference(line: &StructuredLineRecord) -> bool {
    if !line.text.contains("://") && !line.text.contains("www.") {
        return false;
    }
    let mut found = false;
    for run in line
        .spans
        .chunk_by(|left, right| left.is_monospace == right.is_monospace)
    {
        if !run[0].is_monospace {
            continue;
        }
        let printed: String = run.iter().map(|part| part.text.as_str()).collect();
        let body = printed.trim();
        if body.is_empty() {
            continue;
        }
        if !is_address(body) {
            return false;
        }
        found = true;
    }
    found
}

pub fn quotes_code_inline(line: &StructuredLineRecord) -> bool {
    let monospace = line_monospace_ratio(line);
    let text = line.text.trim();
    if monospace == 0.0 || text.contains(COLUMN_GAP) {
        return false;
    }
    if is_web_reference(line) {
        return true;
    }
    let words_in_a_row = text_font_words_in_a_row(line);
    let pieces_of_words = line
        .spans
        .iter()
        .filter(|span| !span.is_monospace)
        .flat_map(|span| span.text.split_whitespace())
        .filter(|word| word.chars().any(char::is_alphabetic))
        .count();
    let mostly_text = monospace < 0.5 && pieces_of_words >= MOSTLY_TEXT_MIN_WORDS;
    let goes_on_in_words = words_in_a_row.iter().sum::<usize>() >= PHRASE_MIN_WORDS
        && words_in_a_row.iter().any(|&words| words >= 2)
        && !COMMENT_MARKERS.iter().any(|marker| text.contains(marker));
    mostly_text || goes_on_in_words
}

/// Which lines are prose that quotes code, by themselves or because they go on with a sentence
/// that the prose above leaves open. Where the font tells code, a listing under a paragraph is a
/// block of its own by now, so whatever stands under an open sentence goes on with it.
pub(crate) fn lines_quoting_code(
    lines: &[StructuredLineRecord],
    code_font_known: bool,
) -> Vec<bool> {
    let mut open_sentence = false;
    let mut open_link = false;
    lines
        .iter()
        .map(|line| {
            let in_text_font = line_monospace_ratio(line) == 0.0;
            let goes_on_with_the_link = open_link && opens_with_the_rest_of_a_link(line);
            let quotes = quotes_code_inline(line)
                || goes_on_with_the_link
                || (open_sentence
                    && !in_text_font
                    && (code_font_known || closes_in_text_font(line)));
            let words = line.text.split_whitespace().count();
            open_sentence = (quotes || (in_text_font && words >= PHRASE_MIN_WORDS))
                && !line.text.trim_end().ends_with(['.', ':', '!', '?']);
            open_link = ends_in_code_font(line) && (goes_on_with_the_link || ends_in_a_link(line));
            quotes
        })
        .collect()
}

fn ends_in_code_font(line: &StructuredLineRecord) -> bool {
    line.spans
        .iter()
        .rev()
        .find(|span| !span.text.trim().is_empty())
        .is_some_and(|span| span.is_monospace)
}

fn ends_in_a_link(line: &StructuredLineRecord) -> bool {
    line.text.split_whitespace().last().is_some_and(|word| {
        word.starts_with("http") || word.starts_with("www.") || word.contains("://")
    })
}

fn opens_with_the_rest_of_a_link(line: &StructuredLineRecord) -> bool {
    let code: String = line
        .spans
        .iter()
        .filter(|span| span.is_monospace)
        .map(|span| span.text.as_str())
        .collect();
    let code = code.trim();
    !code.is_empty()
        && !code.contains(char::is_whitespace)
        && line.text.trim_start().starts_with(code)
}

pub(crate) fn closes_in_text_font(line: &StructuredLineRecord) -> bool {
    let last = line
        .spans
        .iter()
        .rev()
        .find(|span| !span.text.trim().is_empty());
    let is_set_apart = line.text.trim().contains(COLUMN_GAP)
        || COMMENT_MARKERS
            .iter()
            .any(|marker| line.text.contains(marker));
    !is_set_apart
        && last.is_some_and(|span| {
            !span.is_monospace
                && span.text.trim_end().ends_with(|ch: char| {
                    ch.is_alphabetic() || matches!(ch, '.' | ',' | ':' | ';' | ')')
                })
        })
}

const MOSTLY_TEXT_MIN_WORDS: usize = 4;

const PHRASE_MIN_WORDS: usize = 3;

const COLUMN_GAP: &str = "   ";

const COMMENT_MARKERS: [&str; 4] = ["//", "/*", "#", "--"];

const REMARK_OPENINGS: [&str; 4] = [";", "//", "/*", "# "];

const DOTS_FOR_WHAT_IS_LEFT_OUT: [&str; 3] = ["...", ". . .", "…"];

pub fn holds_a_remark(line: &StructuredLineRecord) -> bool {
    let in_text_font =
        |span: &StructuredSpanRecord| !span.is_monospace && !span.text.trim().is_empty();
    let Some(start) = line.spans.iter().position(in_text_font) else {
        return false;
    };
    let (code, text) = line.spans.split_at(start);
    let text: String = text.iter().map(|span| span.text.as_str()).collect();
    let stands_apart = text.starts_with(char::is_whitespace)
        || code
            .iter()
            .rfind(|span| !span.text.is_empty())
            .is_none_or(|span| span.text.ends_with(char::is_whitespace));
    let text = text.trim_start();
    let is_remark = |text: &str| REMARK_OPENINGS.iter().any(|mark| text.starts_with(mark));
    let after_dots = DOTS_FOR_WHAT_IS_LEFT_OUT
        .iter()
        .find_map(|dots| text.strip_prefix(dots))
        .map(str::trim);
    stands_apart
        && (is_remark(text) || after_dots.is_some_and(|rest| rest.is_empty() || is_remark(rest)))
}

pub(crate) fn names_code_in_words(line: &StructuredLineRecord) -> bool {
    !holds_a_remark(line)
        && text_font_words_in_a_row(line)
            .iter()
            .any(|&words| words > 0)
}

fn text_font_words_in_a_row(line: &StructuredLineRecord) -> Vec<usize> {
    let is_code = |span: &StructuredSpanRecord| span.is_monospace && !span.text.trim().is_empty();
    line.spans
        .chunk_by(|one, next| is_code(one) == is_code(next))
        .filter(|stretch| !is_code(&stretch[0]))
        .map(|stretch| {
            let text: String = stretch.iter().map(|span| span.text.as_str()).collect();
            text.split_whitespace()
                .filter(|word| word.chars().any(char::is_alphabetic))
                .count()
        })
        .collect()
}

const CODE_FONT_MIN_RATIO: f64 = 0.9;

pub fn set_in_code_font(lines: &[StructuredLineRecord]) -> bool {
    let (mono, total) = lines
        .iter()
        .flat_map(|line| {
            let has_remark = holds_a_remark(line);
            line.spans
                .iter()
                .filter(move |span| span.is_monospace || !has_remark)
        })
        .map(|span| {
            let count = span.text.chars().filter(|ch| !ch.is_whitespace()).count();
            (if span.is_monospace { count } else { 0 }, count)
        })
        .fold((0, 0), |sum, counts| (sum.0 + counts.0, sum.1 + counts.1));
    total > 0 && mono as f64 >= total as f64 * CODE_FONT_MIN_RATIO
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CodeLineSignals {
    pub is_code: bool,
    pub is_strong: bool,
    pub structural: bool,
    pub notation: bool,
}

pub fn code_line_signals(line: &str, mono_ratio: f64) -> CodeLineSignals {
    let stripped = line.trim();
    if matches!(stripped, "else" | "else:") {
        return CodeLineSignals {
            notation: true,
            ..CodeLineSignals::default()
        };
    }
    if super::is_email_line(stripped) {
        return CodeLineSignals::default();
    }
    let marks = CodeMarks::of(stripped);
    let structural = marks.structural();
    let prose = CodeLineSignals {
        structural,
        ..CodeLineSignals::default()
    };
    let has_rust_attribute = looks_like_rust_attribute_line(stripped);
    if stripped.is_empty()
        || stripped.starts_with("```")
        || stripped.starts_with('|')
        || (stripped.starts_with('#')
            && !marks.preprocessor
            && !marks.shebang
            && !has_rust_attribute)
        || starts_with_list_marker(stripped)
    {
        return prose;
    }

    let leading_ws: usize = line
        .chars()
        .take_while(|ch| ch.is_whitespace())
        .map(|ch| if ch == '\t' { 4 } else { 1 })
        .sum();
    let token_count = stripped.split_whitespace().count();
    if !structural && leading_ws == 0 && token_count >= 4 {
        return prose;
    }
    if leading_ws == 0 && mono_ratio == 0.0 && !has_rust_attribute {
        let is_math = holds_a_math_sign(stripped);
        if is_math || marks.notation_only() {
            return CodeLineSignals {
                notation: structural
                    && !is_math
                    && prose_words(stripped) < PROSE_WORDS_BESIDE_NOTATION,
                ..CodeLineSignals::default()
            };
        }
    }

    let (score, strong) = code_score(
        stripped,
        &marks,
        structural,
        has_rust_attribute,
        leading_ws,
        mono_ratio,
    );
    CodeLineSignals {
        is_code: score >= 2 && (structural || leading_ws >= 4 || mono_ratio >= 0.6),
        is_strong: strong || score >= 4,
        structural,
        notation: false,
    }
}

pub fn take_in_notation_beside_code(signals: &mut [CodeLineSignals]) {
    for index in 1..signals.len() {
        signals[index].is_code |= signals[index].notation && signals[index - 1].is_code;
    }
    for index in (1..signals.len()).rev() {
        signals[index - 1].is_code |= signals[index - 1].notation && signals[index].is_code;
    }
}

fn holds_a_math_sign(text: &str) -> bool {
    text.chars().any(|ch| {
        matches!(ch,
            '\u{370}'..='\u{3FF}'
            | '\u{2100}'..='\u{214F}'
            | '\u{2190}'..='\u{22FF}'
            | '\u{27C0}'..='\u{27EF}'
            | '\u{2980}'..='\u{2AFF}'
            | '\u{1D400}'..='\u{1D7FF}')
    })
}

struct CodeMarks {
    keyword: bool,
    prompt: bool,
    operator: bool,
    preprocessor: bool,
    shebang: bool,
    c_family: bool,
    shell: bool,
    braces: bool,
    call_shape: bool,
    assignment: bool,
    comment: bool,
}

impl CodeMarks {
    fn of(stripped: &str) -> Self {
        Self {
            keyword: starts_with_code_keyword(stripped),
            prompt: CODE_PROMPT_RE.is_match(stripped),
            operator: CODE_OPERATOR_RE.is_match(stripped),
            preprocessor: looks_like_c_preprocessor_line(stripped),
            shebang: looks_like_shebang_line(stripped),
            c_family: looks_like_c_family_code_line(stripped),
            shell: looks_like_shell_command_signal(stripped),
            braces: stripped.contains('{') || stripped.contains('}'),
            call_shape: stripped.contains('(') && stripped.contains(')'),
            assignment: stripped.contains('='),
            comment: stripped.starts_with("//") || stripped.starts_with("/*"),
        }
    }

    fn notation_only(&self) -> bool {
        !(self.keyword
            || self.prompt
            || self.operator
            || self.preprocessor
            || self.shebang
            || self.c_family
            || self.shell
            || self.comment)
    }

    fn structural(&self) -> bool {
        !self.notation_only() || self.braces || self.assignment || self.call_shape
    }
}

fn code_score(
    stripped: &str,
    marks: &CodeMarks,
    structural: bool,
    rust_attribute: bool,
    leading_ws: usize,
    mono_ratio: f64,
) -> (i32, bool) {
    let mut score = 0i32;
    let mut strong = false;
    if marks.preprocessor || marks.shebang || rust_attribute {
        score += 3;
        strong = true;
    }
    if marks.c_family {
        score += 3;
        strong = true;
    }
    if leading_ws >= 4 {
        score += 2;
        strong = true;
    }
    if mono_ratio >= 0.6 {
        score += 1;
        if structural || leading_ws >= 4 {
            score += 2;
            strong = true;
        }
    } else if mono_ratio >= 0.35 {
        score += 1;
    }
    if marks.keyword {
        score += 3;
        strong = true;
    }
    if marks.prompt {
        score += 2;
        strong = true;
    }
    if marks.operator {
        score += 2;
    }
    if marks.braces {
        score += 2;
    }
    if marks.call_shape {
        score += 1;
    }
    if marks.assignment {
        score += 1;
    }
    if marks.comment {
        score += 2;
        strong = true;
    }
    if marks.shell {
        score += 3;
        strong = true;
    }
    if symbol_heavy(stripped) {
        score += 1;
    }
    (score, strong)
}

fn prose_words(stripped: &str) -> usize {
    stripped
        .split_whitespace()
        .map(|word| word.trim_matches(|ch: char| matches!(ch, ',' | '.' | ';' | ':' | '(' | ')')))
        .filter(|word| {
            word.chars().count() >= 2
                && word.starts_with(char::is_lowercase)
                && word.chars().all(|ch| ch.is_alphabetic() || ch == '-')
        })
        .count()
}

const PROSE_WORDS_BESIDE_NOTATION: usize = 4;

fn symbol_heavy(stripped: &str) -> bool {
    let mut alpha = 0usize;
    let mut other = 0usize;
    for ch in stripped.chars() {
        if ch.is_alphanumeric() {
            alpha += 1;
        } else if !ch.is_whitespace() {
            other += 1;
        }
    }
    let denom = alpha + other;
    denom > 0 && other as f64 / denom as f64 >= 0.35 && stripped.chars().count() <= 120
}

pub(crate) fn has_structural_code_signal(stripped: &str) -> bool {
    CodeMarks::of(stripped).structural()
}

pub fn looks_like_c_preprocessor_line(stripped: &str) -> bool {
    let Some(after_hash) = stripped.strip_prefix('#') else {
        return false;
    };
    let directive = after_hash
        .trim_start()
        .split(|ch: char| ch.is_whitespace() || ch == '<' || ch == '"' || ch == '(')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    is_preprocessor_directive(&directive)
}

pub(crate) fn is_preprocessor_directive(directive: &str) -> bool {
    matches!(
        directive,
        "include"
            | "define"
            | "undef"
            | "if"
            | "ifdef"
            | "ifndef"
            | "elif"
            | "else"
            | "endif"
            | "pragma"
            | "error"
            | "warning"
            | "line"
            | "import"
    )
}

pub fn looks_like_shebang_line(stripped: &str) -> bool {
    stripped.starts_with("#!")
        && stripped
            .chars()
            .nth(2)
            .is_some_and(|ch| ch == '/' || ch.is_ascii_alphabetic())
}

pub(crate) fn looks_like_rust_attribute_line(stripped: &str) -> bool {
    (stripped.starts_with("#[") || stripped.starts_with("#![")) && stripped.contains(']')
}

pub fn looks_like_c_family_code_line(stripped: &str) -> bool {
    let stripped = stripped.trim();
    if stripped.is_empty() {
        return false;
    }

    let lower = stripped.to_ascii_lowercase();
    if lower.starts_with("typedef ")
        || lower.starts_with("struct ")
        || lower.starts_with("enum ")
        || lower.starts_with("union ")
    {
        return true;
    }

    let first = lower
        .split(|ch: char| ch.is_whitespace() || ch == '*' || ch == '&')
        .next()
        .unwrap_or_default();
    let starts_with_c_type = matches!(
        first,
        "void"
            | "char"
            | "short"
            | "int"
            | "long"
            | "float"
            | "double"
            | "signed"
            | "unsigned"
            | "size_t"
            | "bool"
            | "_bool"
    ) || names_sized_integer(first)
        || first.ends_with("_t");

    if !starts_with_c_type {
        return false;
    }

    let has_identifier_tail = lower.split_whitespace().nth(1).is_some();
    if !has_identifier_tail {
        return false;
    }

    (stripped.contains('(') && stripped.contains(')'))
        || stripped.ends_with(';')
        || stripped.contains(";}")
}

pub fn looks_like_shell_command_signal(line: &str) -> bool {
    let stripped = line.trim();
    if stripped.is_empty() {
        return false;
    }

    let command_line = stripped
        .strip_prefix("$ ")
        .or_else(|| stripped.strip_prefix("PS> "))
        .or_else(|| stripped.strip_prefix("> "))
        .unwrap_or(stripped)
        .trim_start();

    let mut parts = command_line.split_whitespace();
    let Some(raw_command) = parts.next() else {
        return false;
    };
    match raw_command.trim_matches([';', '|', '&', '(', ')']) {
        "go" => shell_subcommand_signal(
            parts.next(),
            &[
                "build", "run", "test", "mod", "env", "fmt", "vet", "tool", "generate", "list",
            ],
        ),
        "cargo" => shell_subcommand_signal(
            parts.next(),
            &[
                "build", "run", "test", "bench", "check", "fmt", "clippy", "doc", "clean", "add",
                "update",
            ],
        ),
        "git" => shell_subcommand_signal(
            parts.next(),
            &[
                "status", "clone", "pull", "push", "checkout", "switch", "branch", "commit",
                "fetch", "diff", "show", "log", "grep",
            ],
        ),
        "npm" | "pnpm" | "yarn" => shell_subcommand_signal(
            parts.next(),
            &["install", "run", "test", "build", "add", "exec", "dlx"],
        ),
        "python" | "python3" | "pip" | "pip3" | "node" | "docker" | "kubectl" | "helm"
        | "terraform" | "jq" | "curl" | "wget" | "ssh" | "scp" | "rsync" | "grep" | "sed"
        | "awk" | "tar" | "unzip" | "zip" | "ls" | "pwd" | "cd" | "chmod" | "chown" | "mkdir"
        | "rm" | "cp" | "mv" => {
            let mut count = 0;
            for arg in parts.take(6) {
                if looks_like_command_argument(arg) {
                    return true;
                }
                count += 1;
            }
            (1..=2).contains(&count) && !command_line.ends_with(['.', '!', '?', ',', ';', ':'])
        }
        _ => false,
    }
}

fn looks_like_command_argument(arg: &str) -> bool {
    arg.starts_with('-')
        || arg.contains(['/', '\\', '|', '>', '<', '[', ']', '=', '*'])
        || arg
            .trim_end_matches(['.', ',', ';', ':'])
            .split_once('.')
            .is_some_and(|(stem, extension)| !stem.is_empty() && !extension.is_empty())
}

fn names_sized_integer(name: &str) -> bool {
    let width = name
        .strip_prefix("uint")
        .or_else(|| name.strip_prefix("int"))
        .map(|rest| rest.strip_suffix("_t").unwrap_or(rest));
    width.is_some_and(|digits| digits.bytes().all(|b| b.is_ascii_digit()))
}

fn shell_subcommand_signal(first: Option<&str>, expected: &[&str]) -> bool {
    first.is_some_and(|token| {
        expected
            .iter()
            .any(|candidate| token.eq_ignore_ascii_case(candidate))
    })
}

pub fn looks_like_code_continuation_line(line: &str) -> bool {
    let stripped = line.trim();
    if stripped.is_empty() || stripped.starts_with("```") {
        return false;
    }

    let word_count = stripped
        .split_whitespace()
        .filter(|word| !word.trim_matches([')', ']', '}', ',', ';']).is_empty())
        .count();
    let sentence_like = matches!(stripped.chars().last(), Some('.' | '!' | '?'))
        && word_count >= 3
        && !has_structural_code_signal(stripped);
    if sentence_like {
        return false;
    }

    let is_brace_fragment = matches!(stripped, "{" | "}" | "[" | "]" | "(" | ")");
    let has_identifier_dot = contains_identifier_dot(stripped);
    let has_code_delimiter = stripped.contains('"')
        || stripped.contains('(')
        || stripped.contains(')')
        || stripped.contains('{')
        || stripped.contains('}')
        || stripped.contains('[')
        || stripped.contains(']')
        || stripped.contains('/')
        || stripped.contains('\\')
        || stripped.contains('_');

    stripped.chars().count() <= 48
        && (is_brace_fragment || (word_count <= 2 && (has_code_delimiter || has_identifier_dot)))
}

fn contains_identifier_dot(text: &str) -> bool {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() < 3 {
        return false;
    }

    for index in 1..chars.len() - 1 {
        if chars[index] == '.'
            && chars[index - 1].is_ascii_alphanumeric()
            && chars[index + 1].is_ascii_alphanumeric()
            && (chars[index - 1].is_ascii_alphabetic() || chars[index + 1].is_ascii_alphabetic())
        {
            return true;
        }
    }

    false
}
