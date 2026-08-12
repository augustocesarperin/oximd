const APOSTROPHES: &[char] = &['\'', '\u{2019}', '\u{2018}', '\u{2BC}', '`'];
const CONTRACTION_SUFFIXES: [&str; 7] = ["s", "t", "d", "m", "re", "ll", "ve"];

pub fn tidy_prose_spacing(text: String) -> String {
    let text = join_spaced_contractions(&text).unwrap_or(text);
    tighten_quoted_spans(&text).unwrap_or(text)
}

fn join_spaced_contractions(text: &str) -> Option<String> {
    let mut out = String::new();
    let mut copied = 0;
    for (at, _) in text.match_indices(' ') {
        if at < copied || !text[..at].ends_with(char::is_alphabetic) {
            continue;
        }
        let Some(rest) = text[at + 1..]
            .strip_prefix(APOSTROPHES)
            .and_then(|rest| rest.strip_prefix(' '))
        else {
            continue;
        };
        let Some(suffix) = CONTRACTION_SUFFIXES.into_iter().find(|suffix| {
            rest.strip_prefix(suffix).is_some_and(|after| {
                !after.starts_with(char::is_alphanumeric)
                    && !after.trim_start_matches(' ').starts_with(APOSTROPHES)
            })
        }) else {
            continue;
        };
        out.push_str(&text[copied..at]);
        out.push('\'');
        out.push_str(suffix);
        copied = text.len() - rest.len() + suffix.len();
    }
    (copied > 0).then(|| out + &text[copied..])
}

fn tighten_quoted_spans(text: &str) -> Option<String> {
    let quotes: Vec<(usize, char)> = text
        .char_indices()
        .filter(|&(_, ch)| matches!(ch, '"' | '\u{201C}' | '\u{201D}'))
        .collect();
    let mut spaces = Vec::new();
    let mut index = 0;
    while index + 1 < quotes.len() {
        let (open, open_mark) = quotes[index];
        let (close, close_mark) = quotes[index + 1];
        let inner = &text[open + open_mark.len_utf8()..close];
        let is_pair = matches!(
            (open_mark, close_mark),
            ('"', '"') | ('\u{201C}', '\u{201D}')
        );
        let starts_word = text[..open]
            .chars()
            .next_back()
            .is_none_or(|ch| ch.is_whitespace() || "([{".contains(ch));
        let ends_word = text[close + close_mark.len_utf8()..]
            .chars()
            .next()
            .is_none_or(|ch| ch.is_whitespace() || ",.;:!?)]}".contains(ch));
        let padded = inner.len() > 2
            && inner.starts_with(' ')
            && inner.ends_with(' ')
            && !inner[1..inner.len() - 1].starts_with(' ')
            && !inner[1..inner.len() - 1].ends_with(' ');
        if is_pair && starts_word && ends_word && padded {
            spaces.extend([open + open_mark.len_utf8(), close - 1]);
            index += 2;
        } else {
            index += 1;
        }
    }
    if spaces.is_empty() {
        return None;
    }
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    for space in spaces {
        out.push_str(&text[copied..space]);
        copied = space + 1;
    }
    out.push_str(&text[copied..]);
    Some(out)
}

#[cfg(test)]
mod tests {
    fn tidy(text: &str) -> String {
        super::tidy_prose_spacing(text.to_string())
    }

    #[test]
    fn spaced_contractions_are_joined() {
        assert_eq!(tidy("the zone ’ s list"), "the zone's list");
        assert_eq!(tidy("you ' ll see it"), "you'll see it");
        assert_eq!(tidy("we don ' t"), "we don't");
    }

    #[test]
    fn quote_marks_and_unrelated_letters_stay_apart() {
        assert_eq!(tidy("press ' s ' to save"), "press ' s ' to save");
        assert_eq!(tidy("the ' state ' field"), "the ' state ' field");
        assert_eq!(tidy("1 ' s"), "1 ' s");
    }

    #[test]
    fn spaces_padding_a_quoted_phrase_are_removed() {
        assert_eq!(
            tidy("see \" Low On Memory \" in Chapter 17"),
            "see \"Low On Memory\" in Chapter 17"
        );
        assert_eq!(
            tidy("the section “ Reclaiming Pages ” explains"),
            "the section “Reclaiming Pages” explains"
        );
        assert_eq!(tidy("\" one \" and \" two \"."), "\"one\" and \"two\".");
    }

    #[test]
    fn unbalanced_or_interleaved_quotes_are_untouched() {
        for text in [
            "a 12\" pipe and a 3\" pipe",
            "call it \"main.rs\" and run it",
            "see \"Formal Inspections,\" and \"Other Kinds of",
            "review is \"peer pressure.\" In addition to",
            "only one \" quote here",
        ] {
            assert_eq!(tidy(text), text);
        }
    }
}
