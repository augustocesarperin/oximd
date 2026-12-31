use std::ops::Range;
use std::sync::LazyLock;

use oximd_core::{CodeFences, FenceLine, backtick_run};
use regex::bytes::{RegexSet, RegexSetBuilder};

use crate::code_detection::looks_like_shell_command_signal;
use CodeLanguage::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CodeLanguage {
    Rust,
    Go,
    Python,
    Java,
    CSharp,
    JavaScript,
    TypeScript,
    Php,
    C,
    Cpp,
    Shell,
    Sql,
    Toml,
    Json,
    Html,
    Xml,
}

const LANGUAGES: [CodeLanguage; 16] = [
    Rust, Go, Python, Java, CSharp, JavaScript, TypeScript, Php, C, Cpp, Shell, Sql, Toml, Json,
    Html, Xml,
];

impl CodeLanguage {
    pub fn tag(self) -> &'static str {
        match self {
            Rust => "rust",
            Go => "go",
            Python => "python",
            Java => "java",
            CSharp => "csharp",
            JavaScript => "javascript",
            TypeScript => "typescript",
            Php => "php",
            C => "c",
            Cpp => "cpp",
            Shell => "bash",
            Sql => "sql",
            Toml => "toml",
            Json => "json",
            Html => "html",
            Xml => "xml",
        }
    }

    fn from_tag(tag: &str) -> Option<Self> {
        LANGUAGES.into_iter().find(|language| language.tag() == tag)
    }

    fn dialect_of(self) -> Option<Self> {
        match self {
            TypeScript => Some(JavaScript),
            Cpp => Some(C),
            _ => None,
        }
    }
}

struct Rule {
    pattern: &'static str,
    weight: u32,
    languages: &'static [CodeLanguage],
}

const fn rule(pattern: &'static str, weight: u32, languages: &'static [CodeLanguage]) -> Rule {
    Rule {
        pattern,
        weight,
        languages,
    }
}

const RULES: &[Rule] = &[
    rule(
        r"^\s*(pub(\([\w:]+\))?\s+)?(const\s+)?(async\s+)?(unsafe\s+)?fn\s+\w+",
        5,
        &[Rust],
    ),
    rule(r"^\s*pub(\([\w:]+\))?\s+\w", 4, &[Rust]),
    rule(r"^\s*impl\b", 5, &[Rust]),
    rule(r"^\s*(trait|mod)\s+\w+", 4, &[Rust]),
    rule(r"^\s*use\s+\w+::", 5, &[Rust]),
    rule(r"^\s*struct\s+[A-Z]\w*(<.*>)?\s*[{(;]", 3, &[Rust]),
    rule(r"^\s*#!?\[\w+", 5, &[Rust]),
    rule(
        r"\blet\s+mut\b|&mut\b|&self\b|\bdyn\s+[A-Z]|\bunsafe\s*\{",
        4,
        &[Rust],
    ),
    rule(r"\b[a-z_][a-z0-9_]*!(?:[({]|\[(?:[^/]|$))", 4, &[Rust]),
    rule(r"&'[a-z_]+\b|<'[a-z_]+[,>]|'static\b", 4, &[Rust]),
    rule(
        r"::<|\?;\s*$|\bString::|\b(Vec|Box|Rc|Arc|Option|Result)<",
        3,
        &[Rust],
    ),
    rule(r"\bmatch\s+.+\{\s*$|\)\s*->\s*[^{:]+\{\s*$", 3, &[Rust]),
    rule(r"\b(Some|Ok|Err)\(", 2, &[Rust]),
    rule(r"^\s*let\s+[\w$]+\s*=", 1, &[Rust, JavaScript]),
    rule(r"=>([^=]|$)", 1, &[Rust, JavaScript, CSharp]),
    rule(
        r"^\s*(export\s+)?type\s+\w+(<[^>]*>)?\s*=",
        2,
        &[Rust, TypeScript],
    ),
    rule(r"^\s*package\s+\w+\s*$", 5, &[Go]),
    rule(r"^\s*func\s+(\([^)]*\)\s*)?\w+\s*\(", 5, &[Go]),
    rule(r"\bfunc\s*\(", 3, &[Go]),
    rule(
        r"\berr\s*!=\s*nil\b|^\s*type\s+\w+\s+(struct|interface)\b",
        5,
        &[Go],
    ),
    rule(
        r"\bfmt\.\w+|^\s*import\s*\(\s*$|^\s*import\s+\x22[\w./-]+\x22\s*$",
        4,
        &[Go],
    ),
    rule(
        r"^\s*defer\s|\bgo\s+(func\b|\w+\()|\bmake\((\[\]|map\[|chan\b)|\bmap\[\w+\]",
        4,
        &[Go],
    ),
    rule(r"\[\][A-Za-z*][\w.]*\{|<-|\bchan\b|^\s*for\s*\{", 2, &[Go]),
    rule(r":=", 2, &[Go]),
    rule(r"\bnil\b", 1, &[Go]),
    rule(
        r"^\s*(async\s+)?def\s+\w+\s*\(.*\)\s*(->\s*[^:]+)?:\s*$",
        5,
        &[Python],
    ),
    rule(r"^\s*class\s+\w+(\([^)]*\))?:\s*$", 5, &[Python]),
    rule(r"^\s*from\s+[\w.]+\s+import\s|^\s*>>>\s", 5, &[Python]),
    rule(
        r"^\s*except\b.*:\s*$|^\s*elif\b|^\s*raise\s+\w|^\s*pass\s*$|\blambda\s+[\w, ]*:",
        4,
        &[Python],
    ),
    rule(
        r"^\s*(if|while|for|with)\s.+:\s*$|^\s*(else|try|finally)\s*:\s*$",
        3,
        &[Python],
    ),
    rule(
        r"^\s*def\s+\w+\(|__\w+__|\bis\s+(not\s+)?None\b",
        3,
        &[Python],
    ),
    rule(
        r"\bprint\(|\b(True|False|None)\b|\bf['\x22]|\blen\(|\.append\(",
        2,
        &[Python],
    ),
    rule(
        r"^\s*import\s+[\w.]+(\s+as\s+\w+)?(\s*,\s*[\w.]+)*\s*$",
        2,
        &[Python],
    ),
    rule(r"^\s*#\s", 1, &[Python, Shell]),
    rule(r"^\s*@[\w.]+(\(.*\))?\s*$", 1, &[Python, Java, TypeScript]),
    rule(
        r"^\s*(public|private|protected)\s+((static|final|abstract|sealed)\s+)*(class|interface|enum|record)\s+\w+",
        5,
        &[Java, CSharp],
    ),
    rule(
        r"\bSystem\.(out|err)\.print|\bSystem\.(currentTimeMillis|nanoTime|arraycopy|getProperty)\(|^\s*package\s+[a-z][\w.]*;\s*$",
        5,
        &[Java],
    ),
    rule(
        r"^\s*import\s+(static\s+)?[a-z][\w.]*(\.\*|\.[A-Z]\w*);\s*$",
        5,
        &[Java],
    ),
    rule(
        r"^\s*(public|private|protected)\s+((static|final|abstract|synchronized)\s+)*[\w<>\[\], ?]+\s+\w+\s*\(",
        4,
        &[Java, CSharp],
    ),
    rule(
        r"@Override\b|\.stream\(\)|\bCollectors\.|\bString\[\]\s*\w+",
        4,
        &[Java],
    ),
    rule(
        r"\b(List|Map|Set|Optional|Stream|Function|Supplier|Predicate|Comparator)<[A-Z?]",
        3,
        &[Java],
    ),
    rule(r"\bfinal\s+[A-Z]\w*(<.*>)?\s+\w+\s*=", 3, &[Java]),
    rule(r"\bvar\s+\w+\s*=\s*new\b", 3, &[Java, CSharp]),
    rule(
        r"^\s*(public|protected|private)\s+((abstract|final|static)\s+)*(class|interface)\s+\w+.*\b(extends|implements)\s+[A-Z]|^\s*implements\s+[A-Z]|\bthis\(|\.hasNext\(\)",
        4,
        &[Java],
    ),
    rule(
        r"\bboolean\b|\bthrows\s+[A-Z]|\bString\s+\w+\s*[=;,()]|\b(HashMap|ConcurrentHashMap|BigDecimal)\b",
        3,
        &[Java],
    ),
    rule(
        r"^\s*using\s+(static\s+)?[A-Z][\w.]*\s*;\s*$|^\s*namespace\s+[A-Z][\w.]*\s*[{;]?\s*$",
        5,
        &[CSharp],
    ),
    rule(
        r"\{\s*(get|set|init)\s*;|\b(get|set|init)\s*(\{|=>)|^\s*///\s*</?(summary|param|returns|remarks)\b",
        5,
        &[CSharp],
    ),
    rule(
        r"\bConsole\.(Write|WriteLine|ReadLine|ReadKey)\b|\bforeach\s*\(\s*[\w<>\[\]]+\s+\w+\s+in\b|\bnameof\(",
        5,
        &[CSharp],
    ),
    rule(
        r"^\s*(public|private|protected|internal)\s+((static|readonly|sealed|abstract|async|unsafe|new)\s+)*(override|virtual|partial|internal|readonly|async)\b|^\s*internal\s",
        4,
        &[CSharp],
    ),
    rule(
        r"\b(decimal|object)\s+\w+\s*[=;,)]|\basync\s+Task\b|\b(Task|IEnumerable|IList|Dictionary|Func|Action|Span)<|\$\x22",
        3,
        &[CSharp],
    ),
    rule(r"\b(string|bool)\s+\w+\s*[=;,)]", 3, &[CSharp, Cpp]),
    rule(
        r"^\s*(async\s+function\b|function\b\s*\w*\s*\(\s*[a-zA-Z_]\w*\s*[,)=])",
        4,
        &[JavaScript],
    ),
    rule(
        r"\bconsole\.(log|error|warn|info)\(|\brequire\(['\x22]|^\s*import\s.+\sfrom\s+['\x22]",
        5,
        &[JavaScript],
    ),
    rule(
        r"=\s*(async\s+)?(\([^)]*\)|\w+)\s*=>([^=]|$)",
        4,
        &[JavaScript],
    ),
    rule(
        r"^\s*export\s+(default|const|function|class)\b",
        4,
        &[JavaScript],
    ),
    rule(r"\(\s*(\([^)]*\)|\w+)\s*=>([^=]|$)", 3, &[JavaScript]),
    rule(r"\b(document|window)\.\w|\bundefined\b", 3, &[JavaScript]),
    rule(r"^\s*(const|var)\s+[\w$]+\s*=|\.then\(", 2, &[JavaScript]),
    rule(
        r"[\w?!)\]]\s*:\s*(string|number|boolean|any|unknown|never|void)\b|\w\?:\s*\w",
        4,
        &[TypeScript],
    ),
    rule(
        r"^\s*(export\s+)?interface\s+\w+(<[^>]*>)?\s*(extends\s+[\w<>, ]+)?\{",
        4,
        &[TypeScript],
    ),
    rule(
        r"\bas\s+(const|string|number|any|unknown)\b|\b(keyof|readonly)\s",
        4,
        &[TypeScript],
    ),
    rule(r"\):\s*[\w<>\[\]|. ]+\s*(\{|=>)", 3, &[TypeScript]),
    rule(r"<\?php\b|\$[a-zA-Z_]\w*\s*\??->\s*[a-zA-Z_]", 5, &[Php]),
    rule(
        r"\bforeach\s*\(\s*\$\w+\s+as\s+\$|\bfunction\s+\w+\s*\(\s*\$\w+",
        5,
        &[Php],
    ),
    rule(r"^\s*#\s*include\s*[<\x22]", 5, &[C]),
    rule(
        r"^\s*#\s*(define|ifn?def|endif|pragma|undef|if|elif)\b|\bint\s+main\s*\(",
        5,
        &[C],
    ),
    rule(
        r"^\s*typedef\s|\bchar\s*\*\s*\w|\bstruct\s+\w+\s*\*",
        4,
        &[C],
    ),
    rule(
        r"\b(printf|fprintf|sprintf|snprintf|scanf|malloc|calloc|realloc|free|memcpy|memset|strlen|strcpy|strncpy|strcmp|fopen|fclose|perror|exit)\s*\(",
        3,
        &[C],
    ),
    rule(
        r"\bNULL\b|\bsizeof\s*\(|\bunsigned\b|\b(size_t|ssize_t|pid_t|off_t|u?int\d+_t|FILE)\b",
        3,
        &[C],
    ),
    rule(r"\w->\w", 2, &[C]),
    rule(
        r"^\s*((static|extern|const|register)\s+)*(int|char|void|long|short|float|double)\b\s*\**\s*\w+\s*(\[|=|;|,|\()",
        3,
        &[C, Java, CSharp],
    ),
    rule(
        r"\bstd::(vector|unique_ptr|shared_ptr|cout|cerr|endl|pair|make_\w+)\b|\bstd::string\b([^:]|$)|\b(cout|cin|cerr|endl)\b|^\s*template\s*<|^\s*using\s+namespace\b",
        5,
        &[Cpp],
    ),
    rule(
        r"^\s*#\s*include\s*<[a-z_]+>|^\s*class\s+\w+\s*:\s*(public|private|protected)\b",
        5,
        &[Cpp],
    ),
    rule(
        r"^\s*(public|private|protected)\s*:\s*$|\bvirtual\b|\bnullptr\b|\bconstexpr\b",
        4,
        &[Cpp],
    ),
    rule(r"^\s*\$\s+\S", 5, &[Shell]),
    rule(r"^\s*#!\s*/(usr/)?bin/(env\s+)?(ba|z|da)?sh\b", 6, &[Shell]),
    rule(
        r"^\s*(for|while|until)\s+.+;\s*do\s*$|;\s*then\s*$|\s\|\s*(grep|sort|uniq|wc|head|tail|awk|sed|xargs)\b",
        4,
        &[Shell],
    ),
    rule(r"\$\{?[A-Z_][A-Z0-9_]*\}?", 1, &[Shell]),
    rule(
        r"^\s*(SELECT|INSERT\s+INTO|UPDATE|DELETE\s+FROM|CREATE\s+(TABLE|INDEX|VIEW|DATABASE)|ALTER\s+TABLE|DROP\s+TABLE)\b",
        5,
        &[Sql],
    ),
    rule(
        r"\b(FROM|WHERE|JOIN|GROUP\s+BY|ORDER\s+BY|VALUES|PRIMARY\s+KEY|NOT\s+NULL)\b",
        2,
        &[Sql],
    ),
    rule(r"^\s*\[\[?[A-Za-z][\w.-]*\]\]?\s*$", 3, &[Toml]),
    rule(r"^\s*[\w-]+\s*=\s*\{\s*[\w-]+\s*=", 4, &[Toml]),
    rule(
        r"^\s*(version|edition|name|authors|features|members|dependencies)\s*=",
        2,
        &[Toml],
    ),
    rule(
        r"^\s*[a-z][\w-]*\s*=\s*\x22[^\x22]*\x22\s*$",
        1,
        &[Toml, Python],
    ),
    rule(r"^\s*\x22[\w$@./-]+\x22\s*:\s*", 3, &[Json]),
    rule(r"(?i)^\s*<!DOCTYPE\s+html", 6, &[Html]),
    rule(
        r"</?(html|head|body|div|span|p|a|ul|ol|li|script|style|form|input|button|table|tr|td|h[1-6])\b[^>]*>",
        3,
        &[Html],
    ),
    rule(r"^\s*<\?xml\b", 6, &[Xml]),
    rule(
        r"^\s*</?[a-zA-Z][\w:.-]*(\s+[\w:.-]+=\x22[^\x22]*\x22)*\s*/?>",
        1,
        &[Xml, Html],
    ),
];

static RULE_SET: LazyLock<RegexSet> = LazyLock::new(|| {
    RegexSetBuilder::new(RULES.iter().map(|rule| rule.pattern))
        .unicode(false)
        .build()
        .expect("code language rules compile")
});

const SHELL_COMMAND_WEIGHT: u32 = 3;
const CONFIDENT_SCORE: u32 = 4;
const CONFIDENT_MARGIN: u32 = 3;
const MIN_PRIOR_BLOCKS: usize = 3;

#[derive(Clone, Copy, Debug, Default)]
struct LanguageScores([u32; LANGUAGES.len()]);

fn numbered_line(line: &str) -> Option<(u32, &str)> {
    if !line.as_bytes().first()?.is_ascii_digit() {
        return None;
    }
    let (label, body) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    Some((label.parse().ok()?, body))
}

fn syntax_lines<'a>(lines: impl IntoIterator<Item = &'a str>) -> impl Iterator<Item = &'a str> {
    let mut lines = lines
        .into_iter()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .peekable();
    let mut expected = None;
    std::iter::from_fn(move || {
        let line = lines.next()?;
        let Some((n, body)) = numbered_line(line) else {
            expected = None;
            return Some(line);
        };
        let follows = expected == Some(n);
        expected = n.checked_add(1);
        let numbered = follows
            || lines
                .peek()
                .and_then(|s| numbered_line(s))
                .is_some_and(|(next, _)| Some(next) == expected);
        Some(if numbered { body.trim_start() } else { line })
    })
    .filter(|line| !line.is_empty())
}

impl LanguageScores {
    fn of<'a>(lines: impl IntoIterator<Item = &'a str>) -> Self {
        let mut scores = [0u32; LANGUAGES.len()];
        let mut lines = syntax_lines(lines).peekable();
        let first = lines.peek().copied().unwrap_or_default();
        let opener = match first.split_whitespace().next() {
            Some("<?php") => Some(Php),
            Some("<?xml") => Some(Xml),
            Some("<input" | "<img" | "<meta" | "<link") if first.contains('>') => Some(Html),
            _ if opens_with_a_shell_prompt(first) => Some(Shell),
            _ => None,
        };
        if let Some(language) = opener {
            scores[language as usize] = CONFIDENT_SCORE;
            return Self(scores);
        }
        let closing_tag = first.strip_prefix('<').and_then(|line| {
            let (opening, _) = line.split_once('>')?;
            if opening.ends_with('/') {
                return None;
            }
            let tag = opening.split_whitespace().next()?;
            (tag.starts_with(|ch: char| ch.is_ascii_alphabetic())
                && tag
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_:.".contains(&b)))
            .then(|| format!("</{tag}>"))
        });
        let mut paired = false;
        let mut seen = [false; RULES.len()];
        let mut last = "";
        for line in lines {
            last = line;
            if line.starts_with("//") && !line.starts_with("///") {
                continue;
            }
            paired |= closing_tag.as_deref().is_some_and(|tag| line.contains(tag));
            for index in RULE_SET.matches(line.as_bytes()).iter() {
                if std::mem::replace(&mut seen[index], true) {
                    continue;
                }
                let rule = &RULES[index];
                for &language in rule.languages {
                    scores[language as usize] += rule.weight;
                }
            }
            if looks_like_shell_command_signal(line) {
                scores[Shell as usize] += SHELL_COMMAND_WEIGHT;
            }
        }
        if scores[Json as usize] > 0 && first == "{" && last == "}" {
            scores[Json as usize] += 1;
        }
        if paired {
            for language in LANGUAGES {
                if !matches!(language, Html | Xml) {
                    scores[language as usize] = 0;
                }
            }
        }
        for dialect in LANGUAGES {
            if let Some(base) = dialect.dialect_of()
                && scores[dialect as usize] > 0
            {
                scores[dialect as usize] += scores[base as usize];
            }
        }
        Self(scores)
    }

    fn score(&self, language: CodeLanguage) -> u32 {
        self.0[language as usize]
    }

    fn ranked(&self) -> (CodeLanguage, u32, u32) {
        let mut best = (LANGUAGES[0], 0);
        let mut runner_up = 0;
        for language in LANGUAGES {
            let score = self.score(language);
            if score > best.1 {
                runner_up = best.1;
                best = (language, score);
            } else if score > runner_up {
                runner_up = score;
            }
        }
        (best.0, best.1, runner_up)
    }

    fn confident(&self) -> Option<CodeLanguage> {
        self.resolve(None)
    }

    fn resolve(&self, prior: Option<CodeLanguage>) -> Option<CodeLanguage> {
        let (language, best, runner_up) = self.ranked();
        if best >= CONFIDENT_SCORE && best >= runner_up + CONFIDENT_MARGIN {
            return Some(language);
        }
        let prior = prior?;
        if best == 0 || self.score(prior) != best {
            return None;
        }
        let two_way_tie = runner_up == best && self.0.iter().filter(|&&s| s == best).count() == 2;
        (runner_up == 0 || two_way_tie || (best >= CONFIDENT_SCORE && runner_up < CONFIDENT_SCORE))
            .then_some(prior)
    }
}

fn opens_with_a_shell_prompt(line: &str) -> bool {
    line.trim_start_matches(|ch: char| ch.is_whitespace() || !ch.is_ascii())
        .strip_prefix("$ ")
        .and_then(|command| command.trim_start().chars().next())
        .is_some_and(|ch| ch.is_ascii_alphabetic() || matches!(ch, '.' | '/' | '~' | '_'))
}

pub(crate) fn detect_code_language<'a>(
    lines: impl IntoIterator<Item = &'a str>,
) -> Option<CodeLanguage> {
    LanguageScores::of(lines).confident()
}

struct Fence {
    tag: Range<usize>,
    scores: LanguageScores,
}

fn find_fences(markdown: &str) -> Option<Vec<Fence>> {
    let mut fences = Vec::new();
    let mut tracker = CodeFences::default();
    let mut marker_len = 0;
    let mut tag = 0..0;
    let mut body_start = 0;
    let mut offset = 0;
    for line in markdown.split_inclusive('\n') {
        let start = offset;
        offset += line.len();
        match tracker.classify(line) {
            FenceLine::Opening => {
                marker_len = backtick_run(line);
                let end = start + line.trim_end().len();
                let info = line.trim()[marker_len..].trim_start();
                tag = end - info.len()..end;
                body_start = offset;
            }
            FenceLine::Closing => {
                if tag.is_empty() || CodeLanguage::from_tag(&markdown[tag.clone()]).is_some() {
                    fences.push(Fence {
                        tag: tag.clone(),
                        scores: LanguageScores::of(markdown[body_start..start].lines()),
                    });
                }
            }
            FenceLine::Code if backtick_run(line) >= marker_len => return None,
            FenceLine::Code | FenceLine::Text => {}
        }
    }
    (!tracker.is_open()).then_some(fences)
}

fn dominant_language(labels: impl Iterator<Item = CodeLanguage>) -> Option<CodeLanguage> {
    let mut counts = [0usize; LANGUAGES.len()];
    for language in labels {
        counts[language as usize] += 1;
    }
    let mut ranked: Vec<(usize, CodeLanguage)> = LANGUAGES
        .into_iter()
        .map(|language| (counts[language as usize], language))
        .collect();
    ranked.sort_by_key(|&(count, _)| std::cmp::Reverse(count));
    let (top, language) = ranked[0];
    (top >= MIN_PRIOR_BLOCKS && top >= 2 * ranked[1].0).then_some(language)
}

pub fn label_code_fences(markdown: &str) -> String {
    if !markdown.contains("```") {
        return markdown.to_string();
    }
    let Some(fences) = find_fences(markdown).filter(|fences| !fences.is_empty()) else {
        return markdown.to_string();
    };
    let prior = dominant_language(fences.iter().filter_map(|f| f.scores.confident()));
    let mut out = String::with_capacity(markdown.len());
    let mut cursor = 0;
    for Fence { tag, scores } in fences {
        let new = scores.resolve(prior).map_or("", CodeLanguage::tag);
        if &markdown[tag.clone()] != new {
            out.push_str(&markdown[cursor..tag.start]);
            out.push_str(new);
            cursor = tag.end;
        }
    }
    out.push_str(&markdown[cursor..]);
    out
}

#[cfg(test)]
mod tests;
