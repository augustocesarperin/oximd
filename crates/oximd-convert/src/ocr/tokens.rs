use std::collections::HashSet;

use oximd_ocr::{LineBox, ReadLine, ReadWord};

fn identifier(text: &str) -> &str {
    text.trim_matches(|c: char| c.is_ascii_punctuation() && c != '_')
}

fn suspect(name: &str) -> bool {
    let mut letters = name.chars();
    match letters.next() {
        Some('£' | '€' | '¥') => {
            letters.as_str().len() >= 3 && letters.all(|c| c.is_ascii_alphabetic())
        }
        Some(c) if c.is_ascii_uppercase() => {
            name.ends_with(|c: char| c.is_ascii_uppercase())
                && name.bytes().all(|c| c.is_ascii_alphabetic())
                && name.bytes().filter(u8::is_ascii_lowercase).count() == 1
        }
        _ => false,
    }
}

fn word_reading(
    word: &ReadWord,
    line: LineBox,
    pad: f32,
    read: &mut impl FnMut(LineBox) -> Option<ReadLine>,
) -> Option<String> {
    let place = LineBox {
        center: line.at((word.start + word.end) / 2., line.height / 2.),
        length: word.end - word.start + 2. * pad * line.height,
        ..line
    };
    let retry = read(place)?;
    (retry.confidence >= 0.85 && retry.words.len() == 1).then(|| retry.text())
}

pub(super) fn verify(lines: &mut [ReadLine], mut read: impl FnMut(LineBox) -> Option<ReadLine>) {
    let mut edits = Vec::new();
    let mut vocabulary = None;
    for (row, line) in lines.iter().enumerate() {
        for (col, word) in line.words.iter().enumerate() {
            let name = identifier(&word.text);
            if !suspect(name) {
                continue;
            }
            let other = vocabulary.get_or_insert_with(|| {
                lines
                    .iter()
                    .flat_map(|l| &l.words)
                    .map(|w| identifier(&w.text))
                    .collect::<HashSet<_>>()
            });
            if name.is_ascii() && !other.contains(name.to_ascii_uppercase().as_str()) {
                continue;
            }
            let Some(retry) = word_reading(word, line.place, 0.15, &mut read) else {
                continue;
            };
            let new = identifier(&retry);
            let plausible = if name.is_ascii() {
                new.eq_ignore_ascii_case(name) && new.bytes().all(|b| b.is_ascii_uppercase())
            } else {
                new.starts_with(|c: char| c.is_ascii_alphabetic())
                    && new.chars().skip(1).eq(name.chars().skip(1))
            };
            if !plausible || word.text.replacen(name, new, 1) != retry {
                continue;
            }
            if other.contains(new)
                && word_reading(word, line.place, 0.30, &mut read).as_ref() == Some(&retry)
            {
                edits.push((row, col, retry));
            }
        }
    }
    for (row, col, text) in edits {
        lines[row].words[col].text = text;
    }
    for line in lines {
        verify_literal(line, &mut read);
    }
}

// Re-read a malformed quoted escape in context. Spaces may move; no other symbol may.
fn verify_literal(line: &mut ReadLine, read: &mut impl FnMut(LineBox) -> Option<ReadLine>) {
    fn compact(l: &ReadLine) -> String {
        l.words.iter().map(|w| w.text.as_str()).collect()
    }
    if !line.words.iter().any(|w| w.text.contains("'\\")) {
        return;
    }
    let original = compact(line);
    let Some(at) = original.find("'\\") else {
        return;
    };
    let mut suffix = original[at + 2..].chars();
    let change = match (suffix.next(), suffix.next()) {
        (Some('o' | 'O'), Some('\'')) => (at + 2, '0'),
        (Some('n' | 't' | 'r' | '0' | 'b' | 'a' | 'v' | 'f'), Some('′' | '’')) => {
            (at + 3, '\'')
        }
        _ => return,
    };
    let (offset, replacement) = change;
    let mut expected = original;
    let end = expected.ceil_char_boundary(offset + 1);
    expected.replace_range(offset..end, &replacement.to_string());
    let votes = [0.9, 1.15, 1.25]
        .into_iter()
        .filter_map(|scale| {
            read(LineBox {
                height: line.place.height * scale,
                ..line.place
            })
        })
        .filter(|l| compact(l) == expected)
        .take(2)
        .count();
    if votes < 2 {
        return;
    }
    let mut start = 0;
    for w in &mut line.words {
        if offset >= start && end <= start + w.text.len() {
            w.text
                .replace_range(offset - start..end - start, &replacement.to_string());
            break;
        }
        start += w.text.len();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn line(text: &str) -> ReadLine {
        ReadLine {
            place: LineBox {
                center: (120., 25.),
                along: (1., 0.),
                length: 240.,
                height: 45.,
            },
            confidence: 0.96,
            code: false,
            words: text
                .split_whitespace()
                .map(|s| ReadWord {
                    text: s.into(),
                    start: 0.,
                    end: 25.,
                })
                .collect(),
        }
    }

    #[test]
    fn recognition_requires_a_peer_and_two_identical_crops() {
        let mut lines = [line("URL UrL, IoT")];
        let mut tries = ["URL,", "UrL,"].into_iter();
        verify(&mut lines, |_| Some(line(tries.next().unwrap())));
        assert_eq!(lines[0].text(), "URL UrL, IoT");
        verify(&mut lines, |_| Some(line("URL,")));
        assert_eq!(lines[0].text(), "URL URL, IoT");
    }

    #[test]
    fn escape_votes_do_not_rewrite_the_rest_of_a_line() {
        let mut lines = [line(r"x != '\o'")];
        verify(&mut lines, |_| Some(line(r"x == '\0'")));
        assert_eq!(lines[0].text(), r"x != '\o'");
        verify(&mut lines, |_| Some(line(r"x != '\0'")));
        assert_eq!(lines[0].text(), r"x != '\0'");
    }
}
