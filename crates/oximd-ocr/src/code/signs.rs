const PROSE_WORDS: usize = 4;
const LONGEST_OPERATOR: usize = 3;
const QUOTES: [char; 3] = ['"', '“', '”'];
const REMARKS: [&str; 2] = ["//", "/*"];
const REMARK_STARTS: [&str; 3] = ["*", "#", "--"];
const OPERATORS: [&str; 16] = [
    "==", "!=", "<=", ">=", "+=", "-=", "->", "=>", "::", "//", "/*", "*/", "</", "/>", "=\"", "({",
];
const OPERATORS_APART: [&str; 2] = ["&&", "||"];
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) enum Reads {
    Code,
    SignsOfCode,
    Either,
    Prose,
}

impl Reads {
    pub(super) fn tells_code(self) -> bool {
        matches!(self, Self::Code | Self::SignsOfCode)
    }
}

pub(super) fn by_signs(line: &str) -> Reads {
    let words = || {
        let words = line.split_whitespace();
        words.filter(|word| !is_an_address(word) && !is_a_rule(word))
    };
    let does_something = || assigns(line) || words().any(makes_a_call);
    let names_a_member = || words().any(names_a_member);
    if is_prose(line) || refers_to_pages(line) {
        Reads::Prose
    } else if opens_or_closes_a_block(line)
        || is_a_tag(line)
        || is_a_directive(line)
        || words().any(holds_an_operator)
        || (line.ends_with(';') || names_a_member()) && does_something()
    {
        Reads::Code
    } else if line.ends_with(';') || names_a_member() || does_something() {
        Reads::SignsOfCode
    } else {
        Reads::Either
    }
}

fn opens_or_closes_a_block(line: &str) -> bool {
    line.starts_with('}')
        || line.ends_with('{')
        || line.ends_with('}') && (!line.contains('{') || line.contains(';'))
}

fn is_a_tag(line: &str) -> bool {
    line.starts_with('<') && line.ends_with('>')
}

fn is_a_directive(line: &str) -> bool {
    let name = line.strip_prefix('#');
    name.is_some_and(|name| name.starts_with(|ch: char| ch.is_ascii_lowercase()))
}

fn is_an_address(word: &str) -> bool {
    word.contains("://") || word.contains("www.") || word.contains('@')
}

fn is_a_rule(word: &str) -> bool {
    let mut signs = word.chars();
    let first = signs.next();
    word.len() > LONGEST_OPERATOR && signs.all(|sign| Some(sign) == first)
}

fn refers_to_pages(line: &str) -> bool {
    line.rsplit_once(',').is_some_and(|(_, pages)| {
        let pages = pages.trim();
        pages.starts_with(|ch: char| ch.is_ascii_digit())
            && pages
                .chars()
                .all(|ch| ch.is_ascii_digit() || "-–".contains(ch))
    })
}

fn is_part_of_a_name(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

fn is_name(name: &str) -> bool {
    name.len() > 1
        && name
            .bytes()
            .all(|ch| ch.is_ascii_alphabetic() || ch == b'_')
}

fn last_name(text: &str) -> &str {
    let mut names = text.rsplit(|ch: char| !is_part_of_a_name(ch));
    names.next().unwrap_or_default()
}

fn holds_an_operator(word: &str) -> bool {
    let counts_up =
        word.contains("++") && word.trim_start_matches('+').starts_with(char::is_lowercase);
    let calls = word
        .split_once("()")
        .is_some_and(|(name, _)| is_name(last_name(name)));
    counts_up
        || calls
        || OPERATORS_APART.contains(&word)
        || OPERATORS.iter().any(|sign| word.contains(sign))
}

fn names_a_member(word: &str) -> bool {
    word.split_once('.').is_some_and(|(name, rest)| {
        let member = rest.split(|ch: char| !is_part_of_a_name(ch)).next();
        let is_in_code = rest.starts_with(char::is_lowercase) || rest.contains(['(', ')', '[']);
        is_name(last_name(name)) && member.is_some_and(is_name) && is_in_code
    })
}

fn makes_a_call(word: &str) -> bool {
    word.split_once('(')
        .is_some_and(|(name, given)| is_name(last_name(name)) && !given.starts_with("s)"))
}

fn assigns(line: &str) -> bool {
    line.split_once('=').is_some_and(|(name, value)| {
        let name = name.trim_end();
        (is_name(last_name(name)) || name.ends_with(']')) && !value.trim().is_empty()
    })
}

fn is_prose(line: &str) -> bool {
    if REMARK_STARTS.iter().any(|mark| line.starts_with(mark)) {
        return false;
    }
    let remark = REMARKS.iter().filter_map(|mark| line.find(mark)).min();
    let line = &line[..remark.unwrap_or(line.len())];
    let unquoted: Vec<&str> = line.split(QUOTES).step_by(2).collect();
    let text = without_arguments(&unquoted.join("\""));
    let is_word = |word: &str| {
        let word = word.trim_end_matches(['.', ',', ';', ':']);
        word.chars().count() > 1 && word.chars().all(char::is_alphabetic)
    };
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut runs = words.chunk_by(|a, b| is_word(a) && is_word(b));
    runs.any(|run| run.len() >= PROSE_WORDS)
}

fn without_arguments(line: &str) -> String {
    let (mut depth, mut previous) = (0usize, ' ');
    let mut kept = String::with_capacity(line.len());
    for ch in line.chars() {
        match ch {
            '(' if depth > 0 || is_part_of_a_name(previous) => depth += 1,
            ')' if depth > 0 => depth -= 1,
            _ if depth == 0 => kept.push(ch),
            _ => {}
        }
        previous = ch;
    }
    kept
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_of_code_is_told_by_its_signs() {
        for code in [
            "public void Add(string name) {",
            "}",
            "} else {",
            "get { return _radius; }",
            "if (a == b)",
            "if (at >= _names.Length)",
            "stack.push(value)",
            "self.top = -1",
            "total = total + next;",
            "list[at] = at * at;",
            "print(total);",
            "getchar()",
            "++lines;",
            "#include <stdio.h>",
            "<runtime>",
            "throw new Exception(\"it must be greater than zero.\");",
            "x = 1; // this is the first of them",
            "public void Sort(int[] list, int low, int high, int middle) {",
        ] {
            assert_eq!(by_signs(code), Reads::Code, "{code}");
        }
        for perhaps in [
            "int count;",
            "def push(self, value):",
            "count = 0",
            "return self.items",
            "(1) reader.py",
            "estado civil;",
        ] {
            assert_eq!(by_signs(perhaps), Reads::SignsOfCode, "{perhaps}");
        }
        assert_eq!(by_signs("else:"), Reads::Either);
    }

    #[test]
    fn the_signs_of_lists_forms_and_sums_are_no_code() {
        for plain in [
            "a) nome completo;",
            "I - multa (dez por cento);",
            "( ) Sim ( ) Não",
            "() Sim () Não",
            "Dr.Silva",
            "The end of it. Another one",
            "i.e. the first of them (see p. 12)",
            "C++ Primer",
            "Ca++ 5 mg",
            "Total =====",
            "f(x) = x + 1",
            "A = {1, 2, 3}",
            "||x|| = 1",
            "https://www.example.org/first",
            "www.example.org or someone@example.org",
        ] {
            assert_ne!(by_signs(plain), Reads::Code, "{plain}");
        }
    }

    #[test]
    fn a_sentence_and_an_entry_of_an_index_are_prose() {
        for prose in [
            "this is the first of them (see below)",
            "the function getchar() gives one letter;",
            "std::vector, 12",
            "getchar(), 15, 47-49",
        ] {
            assert_eq!(by_signs(prose), Reads::Prose, "{prose}");
        }
        assert_ne!(by_signs("* gives back the first of them"), Reads::Prose);
    }
}
