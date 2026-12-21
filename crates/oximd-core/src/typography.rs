pub const BULLET_GLYPHS: [char; 19] = [
    '\u{2022}',
    '\u{25e6}',
    '\u{25cb}',
    '\u{25cf}',
    '\u{25aa}',
    '\u{25a0}',
    '\u{2023}',
    '\u{2043}',
    '\u{26aa}',
    '\u{26ab}',
    '\u{25fc}',
    '\u{25fe}',
    '\u{25b8}',
    '\u{25d8}',
    '\u{274d}',
    '\u{274f}',
    '\u{2751}',
    '\u{1f784}',
    '\u{1f78d}',
];

pub const SCRIPT_MAX_SIZE_RATIO: f64 = 0.85;

const MARKDOWN_BULLETS: [char; 4] = ['-', '*', '+', '\u{b7}'];
const CLOSING_MARKS: [char; 7] = ['"', '\'', '\u{201d}', '\u{2019}', '\u{bb}', ')', ']'];

pub fn is_bullet_glyph(ch: char) -> bool {
    BULLET_GLYPHS.contains(&ch)
}

pub fn is_list_marker_glyph(ch: char) -> bool {
    is_bullet_glyph(ch) || ('\u{E000}'..='\u{F8FF}').contains(&ch)
}

pub fn is_item_sign(ch: char) -> bool {
    is_list_marker_glyph(ch)
        || matches!(
            u32::from(ch),
            0x203A | 0xBB | 0x2190..=0x21FF | 0x2219 | 0x22A0 | 0x25A0..=0x2775 | 0x2794..=0x27BF | 0x2B00..=0x2BFF
                | 0x1F5F0..=0x1F5F9 | 0x1F650..=0x1F67F | 0x1F780..=0x1F7D8 | 0x1F800..=0x1F8FF
        )
}

pub fn starts_with_list_marker(line: &str) -> bool {
    split_list_marker(line).is_some()
}

pub fn split_list_marker(line: &str) -> Option<(&str, &str)> {
    let mut chars = line.chars();
    let first = chars.next()?;
    let rest = chars.as_str();
    let after_marker = if MARKDOWN_BULLETS.contains(&first) || is_list_marker_glyph(first) {
        Some(rest)
    } else if first.is_numeric() {
        rest.trim_start_matches(char::is_numeric)
            .strip_prefix(['.', ')'])
    } else if first.is_ascii_alphabetic() {
        rest.strip_prefix(['.', ')'])
    } else {
        None
    }?;
    let text = after_marker.trim_start();
    (text.len() < after_marker.len()).then(|| line.split_at(line.len() - text.len()))
}

const MAX_PAGE_DIGITS: usize = 4;

pub fn is_page_reference(reference: &str) -> bool {
    reference.split(['-', '\u{2013}']).all(|page| {
        (1..=MAX_PAGE_DIGITS).contains(&page.len()) && page.chars().all(|ch| ch.is_ascii_digit())
    })
}

pub fn is_page_reference_list(line: &str) -> bool {
    let mut references = line
        .split([',', ' '])
        .filter(|reference| !reference.is_empty())
        .peekable();
    references.peek().is_some() && references.all(is_page_reference)
}

pub fn ends_with_page_reference(line: &str) -> bool {
    line.rsplit_once(", ").is_some_and(|(term, reference)| {
        term.chars().any(char::is_alphabetic)
            && !reference.is_empty()
            && is_page_reference(reference)
    })
}

pub fn trim_closing_marks(text: &str) -> &str {
    text.trim_end().trim_end_matches(CLOSING_MARKS)
}

pub fn writes_without_spaces(ch: char) -> bool {
    matches!(
        u32::from(ch),
        0x3000..=0x312F
            | 0x31F0..=0x31FF
            | 0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xF900..=0xFAFF
            | 0xFF01..=0xFF60
            | 0x20000..=0x2FFFF
    )
}

pub fn needs_space_between(left: &str, right: &str) -> bool {
    !matches!(
        (left.trim_end().chars().next_back(), right.trim_start().chars().next()),
        (Some(before), Some(after)) if writes_without_spaces(before) && writes_without_spaces(after)
    ) && !continues_a_web_address(left, right)
}

const ADDRESS_MARKS: [char; 9] = ['/', '-', '_', '?', '&', '=', '#', '%', '~'];

fn continues_a_web_address(left: &str, right: &str) -> bool {
    let (Some(piece), Some(next)) = (
        left.split_whitespace().next_back(),
        right.split_whitespace().next(),
    ) else {
        return false;
    };
    let piece = piece.trim_start_matches(['*', '_', '(', '<', '[', '"']);
    let opens_an_address = ["http://", "https://", "www."].iter().any(|scheme| {
        piece
            .get(..scheme.len())
            .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
    });
    let next = next.trim_start_matches(['*', '_']);
    let path_goes_on = next
        .trim_end_matches(['.', ',', ';', ':', ')', '*', '_', '>'])
        .contains(['/', '.']);
    opens_an_address
        && (next.starts_with('.') && path_goes_on
            || next.starts_with(ADDRESS_MARKS)
            || piece.ends_with(ADDRESS_MARKS) && path_goes_on)
}

pub fn is_full_stop(ch: char) -> bool {
    matches!(
        ch,
        '.' | '!'
            | '?'
            | '\u{3002}'
            | '\u{ff01}'
            | '\u{ff1f}'
            | '\u{061f}'
            | '\u{06d4}'
            | '\u{0964}'
            | '\u{0965}'
    )
}

pub fn control_char_text(ch: char) -> Option<&'static str> {
    match ch as u32 {
        0x81 => Some(" "),
        0x83 | 0x85 => Some("..."),
        0x84 | 0x97 => Some("\u{2014}"),
        0x96 => Some("\u{2013}"),
        0x8B => Some("<"),
        0x8D | 0x8E | 0x93 | 0x94 => Some("\""),
        0x90..=0x92 => Some("'"),
        0x95 => Some("-"),
        0x9B => Some(">"),
        0x80..=0x9F => Some(" "),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_markers_are_recognised_in_every_form() {
        for line in [
            "- item",
            "* item",
            "+ item",
            "\u{2022} item",
            "\u{25cb} item",
            "\u{25e6} item",
            "\u{b7} item",
            "\u{25cf} item",
            "\u{25aa} item",
            "\u{25a0} item",
            "\u{2023} item",
            "\u{2043} item",
            "1. item",
            "12) item",
            "a. item",
            "B) item",
            "\u{2022}\titem",
        ] {
            assert!(starts_with_list_marker(line), "{line:?}");
        }
    }

    #[test]
    fn text_that_only_resembles_a_marker_is_not_a_list_item() {
        for line in [
            "",
            "-",
            "-item",
            "1.5 apples",
            "e.g. this",
            "ab. item",
            "1.item",
            " - indented",
            "\u{a7} 3",
            "x",
        ] {
            assert!(!starts_with_list_marker(line), "{line:?}");
        }
    }

    #[test]
    fn closing_quotes_and_brackets_are_trimmed_from_the_end() {
        assert_eq!(trim_closing_marks("a \"nice nurse.\"  "), "a \"nice nurse.");
        assert_eq!(
            trim_closing_marks("it ended.\u{201d}\u{2019})"),
            "it ended."
        );
        assert_eq!(trim_closing_marks("[see 3.]"), "[see 3.");
        assert_eq!(trim_closing_marks("plain"), "plain");
    }

    #[test]
    fn chinese_and_japanese_join_without_a_space_and_korean_keeps_it() {
        assert!(!needs_space_between(
            "\u{548c}\u{5e73}\u{4e0e}\u{81ea}",
            "\u{7531}"
        ));
        assert!(!needs_space_between(
            "\u{6587}\u{7ae0}\u{306f}",
            "\u{307e}\u{305f}"
        ));
        assert!(!needs_space_between(
            "\u{8bae}\u{7a0b}\u{3002}",
            "\u{6211}\u{4eec}"
        ));
        assert!(needs_space_between(
            "\u{d55c}\u{ad6d}\u{c5b4}",
            "\u{c0ac}\u{c6a9}"
        ));
        assert!(needs_space_between("Agenda", "2030"));
        assert!(needs_space_between("\u{8bae}\u{7a0b}", "2030"));
    }

    #[test]
    fn a_web_address_broken_at_the_line_end_goes_on_without_a_space() {
        for (left, right) in [
            ("Visit *https://python", ".org/* now"),
            ("see http://www.sco.com/", "developers/devspecs/.)"),
            ("at <http://learning", "-log.herokuapp.com/>"),
            ("read https://doc.rust-", "lang.org/cargo/ first"),
        ] {
            assert!(!needs_space_between(left, right), "{left} | {right}");
        }
        for (left, right) in [
            ("at https://example.com/", "for details"),
            ("at https://example.com.", "Then e.g. this"),
            ("the prefix www.", "example.org works"),
            ("a slash /", ".hidden files"),
        ] {
            assert!(needs_space_between(left, right), "{left} | {right}");
        }
    }

    #[test]
    fn full_stops_of_every_script_end_a_sentence() {
        for ch in [
            '.', '!', '?', '\u{3002}', '\u{ff01}', '\u{ff1f}', '\u{061f}', '\u{06d4}', '\u{0964}',
        ] {
            assert!(is_full_stop(ch), "{ch:?}");
        }
        for ch in [',', ';', ':', '\u{ff0c}', '\u{3001}', 'a'] {
            assert!(!is_full_stop(ch), "{ch:?}");
        }
    }

    #[test]
    fn a_symbol_font_code_before_the_text_of_a_line_marks_a_list_item() {
        assert!(starts_with_list_marker("\u{f06c} to Share"));
        assert!(!starts_with_list_marker("\u{f05a}"));
        assert!(!starts_with_list_marker("Press \u{f05a} or Enter"));
    }

    #[test]
    fn only_unambiguous_glyphs_are_bullets() {
        for ch in [
            '\u{2022}',
            '\u{25cf}',
            '\u{26ab}',
            '\u{25a0}',
            '\u{25fe}',
            '\u{1f78d}',
        ] {
            assert!(is_bullet_glyph(ch), "{ch:?}");
        }
        for ch in ['-', '*', '\u{b7}', '\u{2013}', 'o', '.'] {
            assert!(!is_bullet_glyph(ch), "{ch:?}");
        }
    }
}
