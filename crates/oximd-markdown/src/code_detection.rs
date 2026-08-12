use super::{CODE_OPERATOR_RE, CODE_PROMPT_RE, MARKDOWN_LIST_RE, starts_with_code_keyword};
use oximd_core::StructuredLineRecord;

pub(crate) fn line_monospace_ratio(line: &StructuredLineRecord) -> f64 {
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

const CODE_FONT_MIN_RATIO: f64 = 0.9;

pub fn set_in_code_font(lines: &[StructuredLineRecord]) -> bool {
    let (mono, total) = lines
        .iter()
        .flat_map(|line| &line.spans)
        .map(|span| {
            let count = span.text.chars().filter(|ch| !ch.is_whitespace()).count();
            (if span.is_monospace { count } else { 0 }, count)
        })
        .fold((0, 0), |sum, counts| (sum.0 + counts.0, sum.1 + counts.1));
    total > 0 && mono as f64 >= total as f64 * CODE_FONT_MIN_RATIO
}

pub(crate) fn code_line_flags(line: &str, mono_ratio: f64) -> (bool, bool) {
    let trimmed = line.trim_end();
    let stripped = trimmed.trim_start();
    if stripped.is_empty() {
        return (false, false);
    }
    let has_preprocessor = looks_like_c_preprocessor_line(stripped);
    let has_shebang = looks_like_shebang_line(stripped);
    let has_rust_attribute = looks_like_rust_attribute_line(stripped);
    let has_c_family_line = looks_like_c_family_code_line(stripped);
    if stripped.starts_with("```")
        || stripped.starts_with('|')
        || (stripped.starts_with('#') && !has_preprocessor && !has_shebang && !has_rust_attribute)
        || MARKDOWN_LIST_RE.is_match(stripped)
    {
        return (false, false);
    }

    let leading_ws = line.chars().take_while(|ch| ch.is_whitespace()).count();
    let mut score = 0i32;
    let mut strong = false;
    let structural_signal = has_structural_code_signal(stripped);
    let has_keyword = starts_with_code_keyword(stripped);
    let has_prompt = CODE_PROMPT_RE.is_match(stripped);
    let has_operator = CODE_OPERATOR_RE.is_match(stripped);
    let has_braces = stripped.contains('{') || stripped.contains('}');
    let has_call_shape = stripped.contains('(') && stripped.contains(')');
    let has_assignment = stripped.contains('=');
    let has_comment = stripped.starts_with("//") || stripped.starts_with("/*");
    let has_shell_command = looks_like_shell_command_signal(stripped);

    if has_preprocessor || has_shebang || has_rust_attribute {
        score += 3;
        strong = true;
    }
    if has_c_family_line {
        score += 3;
        strong = true;
    }
    if leading_ws >= 4 {
        score += 2;
        strong = true;
    }
    if mono_ratio >= 0.6 {
        score += 1;
        if structural_signal || leading_ws >= 4 {
            score += 2;
            strong = true;
        }
    } else if mono_ratio >= 0.35 {
        score += 1;
    }
    if has_keyword {
        score += 3;
        strong = true;
    }
    if has_prompt {
        score += 2;
        strong = true;
    }
    if has_operator {
        score += 2;
    }
    if has_braces {
        score += 2;
    }
    if has_call_shape {
        score += 1;
    }
    if has_assignment {
        score += 1;
    }
    if has_comment {
        score += 2;
        strong = true;
    }
    if has_shell_command {
        score += 3;
        strong = true;
    }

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
    if denom > 0 {
        let ratio = other as f64 / denom as f64;
        if ratio >= 0.35 && stripped.chars().count() <= 120 {
            score += 1;
        }
    }

    let token_count = stripped.split_whitespace().count();
    let total_token_len = stripped.split_whitespace().map(str::len).sum::<usize>();
    let avg_token_len = if token_count == 0 {
        0.0
    } else {
        total_token_len as f64 / token_count as f64
    };
    if !structural_signal && leading_ws == 0 && token_count >= 4 {
        return (false, false);
    }
    let looks_like_spaced_prose = mono_ratio >= 0.6
        && !structural_signal
        && leading_ws == 0
        && token_count >= 4
        && avg_token_len <= 2.4;
    if looks_like_spaced_prose {
        return (false, false);
    }

    let is_code = score >= 2 && (structural_signal || leading_ws >= 4 || mono_ratio >= 0.6);
    let is_strong = strong || score >= 4;
    (is_code, is_strong)
}

pub(crate) fn has_structural_code_signal(stripped: &str) -> bool {
    starts_with_code_keyword(stripped)
        || CODE_PROMPT_RE.is_match(stripped)
        || CODE_OPERATOR_RE.is_match(stripped)
        || looks_like_c_preprocessor_line(stripped)
        || looks_like_shebang_line(stripped)
        || looks_like_c_family_code_line(stripped)
        || looks_like_shell_command_signal(stripped)
        || stripped.contains('{')
        || stripped.contains('}')
        || stripped.contains('=')
        || (stripped.contains('(') && stripped.contains(')'))
        || stripped.starts_with("//")
        || stripped.starts_with("/*")
}

pub(crate) fn looks_like_c_preprocessor_line(stripped: &str) -> bool {
    let Some(after_hash) = stripped.strip_prefix('#') else {
        return false;
    };
    let directive = after_hash
        .trim_start()
        .split(|ch: char| ch.is_whitespace() || ch == '<' || ch == '"' || ch == '(')
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    matches!(
        directive.as_str(),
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

pub(crate) fn looks_like_shebang_line(stripped: &str) -> bool {
    stripped.starts_with("#!")
        && stripped
            .chars()
            .nth(2)
            .is_some_and(|ch| ch == '/' || ch.is_ascii_alphabetic())
}

pub(crate) fn looks_like_rust_attribute_line(stripped: &str) -> bool {
    (stripped.starts_with("#[") || stripped.starts_with("#![")) && stripped.contains(']')
}

pub(crate) fn looks_like_c_family_code_line(stripped: &str) -> bool {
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
    ) || first.starts_with("uint")
        || first.starts_with("int")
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

pub(crate) fn looks_like_shell_command_signal(line: &str) -> bool {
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
    let command = normalize_shell_command_token(raw_command);
    let rest: Vec<&str> = parts.take(6).collect();
    if rest.is_empty() {
        return false;
    }

    match command.as_str() {
        "go" => shell_subcommand_signal(
            rest.first().copied(),
            &[
                "build", "run", "test", "mod", "env", "fmt", "vet", "tool", "generate", "list",
            ],
        ),
        "cargo" => shell_subcommand_signal(
            rest.first().copied(),
            &[
                "build", "run", "test", "bench", "check", "fmt", "clippy", "doc", "clean", "add",
                "update",
            ],
        ),
        "git" => shell_subcommand_signal(
            rest.first().copied(),
            &[
                "status", "clone", "pull", "push", "checkout", "switch", "branch", "commit",
                "fetch", "diff", "show", "log", "grep",
            ],
        ),
        "npm" | "pnpm" | "yarn" => shell_subcommand_signal(
            rest.first().copied(),
            &["install", "run", "test", "build", "add", "exec", "dlx"],
        ),
        "python" | "python3" | "pip" | "pip3" | "node" | "docker" | "kubectl" | "helm"
        | "terraform" | "jq" | "curl" | "wget" | "ssh" | "scp" | "rsync" | "grep" | "sed"
        | "awk" | "tar" | "unzip" | "zip" | "ls" | "pwd" | "cd" | "chmod" | "chown" | "mkdir"
        | "rm" | "cp" | "mv" => {
            command_line.contains("://")
                || command_line.contains(" --")
                || command_line.contains(" -")
                || command_line.contains('|')
                || command_line.contains('>')
                || command_line.contains('<')
                || command_line.contains('/')
                || command_line.contains('\\')
                || command_line.contains('[')
                || command_line.contains(']')
                || command_line.contains('.')
                || rest.len() <= 2
        }
        _ => false,
    }
}

fn normalize_shell_command_token(raw_command: &str) -> String {
    raw_command
        .trim_matches(|ch: char| matches!(ch, ';' | '|' | '&' | '(' | ')'))
        .to_ascii_lowercase()
}

fn shell_subcommand_signal(first: Option<&str>, expected: &[&str]) -> bool {
    first
        .map(|token| {
            let normalized = token.to_ascii_lowercase();
            expected.iter().any(|candidate| *candidate == normalized)
        })
        .unwrap_or(false)
}

pub(crate) fn looks_like_code_continuation_line(line: &str) -> bool {
    let stripped = line.trim();
    if stripped.is_empty() || stripped.starts_with("```") {
        return false;
    }

    let word_count = stripped.split_whitespace().count();
    let sentence_like = matches!(stripped.chars().last(), Some('.' | '!' | '?'))
        && word_count >= 3
        && !has_structural_code_signal(stripped);
    if sentence_like {
        return false;
    }

    let is_brace_fragment = matches!(stripped, "{" | "}" | "[" | "]" | "(" | ")");
    let has_identifier_dot = contains_identifier_dot(stripped);
    let has_codeish_delimiter = stripped.contains('"')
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
        && (is_brace_fragment || (word_count <= 2 && (has_codeish_delimiter || has_identifier_dot)))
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
        {
            return true;
        }
    }

    false
}
