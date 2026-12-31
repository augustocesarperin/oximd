pub(super) fn detect_math_signal(text: &str) -> bool {
    content_lines(text).any(line_looks_math_heavy)
}

pub(super) fn detect_document_math_signal(text: &str) -> bool {
    let mut implicit_lines = 0usize;
    for line in content_lines(text) {
        if contains_explicit_math_markup(line) {
            return true;
        }
        if line_looks_math_heavy(line) {
            implicit_lines += 1;
        }
    }
    implicit_lines >= 2
}

fn content_lines(text: &str) -> impl Iterator<Item = &str> {
    text.lines().map(str::trim).filter(|line| !line.is_empty())
}

fn line_looks_math_heavy(line: &str) -> bool {
    if contains_explicit_math_markup(line) {
        return true;
    }
    let has_relation = line
        .chars()
        .any(|ch| matches!(ch, '=' | '<' | '>' | '≤' | '≥'));
    let has_power = line.contains('^') || line.contains("_{");
    let has_operator = line
        .chars()
        .any(|ch| matches!(ch, '=' | '<' | '>' | '^' | '_' | '±' | '×' | '÷'));
    line.chars().any(char::is_alphabetic) && (has_relation || has_power) && has_operator
}

fn contains_explicit_math_markup(text: &str) -> bool {
    [
        "$$", "\\(", "\\)", "\\[", "\\]", "\\int", "\\sum", "\\frac", "\\sqrt",
    ]
    .iter()
    .any(|marker| text.contains(marker))
}

pub(super) fn detect_encoding_issues(text: &str) -> bool {
    let chars = text.chars().count();
    let replacement = text.chars().filter(|&ch| ch == '\u{fffd}').count();
    let control = text
        .chars()
        .filter(|&ch| ch.is_control() && !matches!(ch, '\n' | '\r' | '\t'))
        .count();
    (replacement >= 2 && replacement * 100 > chars) || (control >= 3 && control * 100 > chars * 3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn math_signal_needs_a_relation_or_markup_beside_letters() {
        assert!(detect_math_signal("Let x = y + 2"));
        assert!(detect_math_signal("\\frac{a}{b}"));
        assert!(!detect_math_signal("Plain prose without symbols."));
        assert!(!detect_math_signal("1 = 1"));
    }

    #[test]
    fn document_math_signal_wants_markup_or_two_formula_lines() {
        assert!(detect_document_math_signal("$$a+b$$"));
        assert!(!detect_document_math_signal("Only x = 1 here.\nAnd prose."));
        assert!(detect_document_math_signal("x = 1\ny < 2"));
    }

    #[test]
    fn encoding_issues_track_replacement_and_control_density() {
        assert!(detect_encoding_issues("ab\u{fffd}\u{fffd}cd"));
        assert!(!detect_encoding_issues(&format!(
            "{}\u{fffd}\u{fffd}",
            "a".repeat(500)
        )));
        assert!(detect_encoding_issues("a\u{1}b\u{2}c\u{3}"));
        assert!(!detect_encoding_issues("tabs\tand\nnewlines\r\n"));
    }
}
