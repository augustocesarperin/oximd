use std::borrow::Cow;
use std::sync::LazyLock;

use encoding_rs::{Encoding, ISO_2022_JP, UTF_8, UTF_16BE, UTF_16LE, WINDOWS_1252};
use regex::bytes::Regex;

const DECLARATION_WINDOW: usize = 4096;

static DECLARED_CHARSET_RE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r#"(?i-u)(?:<\?xml\s[^>]*?encoding|<meta\s[^>]*?charset)\s*=\s*["']?\s*([a-z0-9_.:-]+)"#,
    )
    .expect("valid charset regex")
});

pub(crate) fn decode_markup(bytes: &[u8]) -> Cow<'_, str> {
    let encoding = Encoding::for_bom(bytes).map_or_else(|| encoding_of(bytes), |(found, _)| found);
    encoding.decode_with_bom_removal(bytes).0
}

fn encoding_of(bytes: &[u8]) -> &'static Encoding {
    match bytes {
        [b'<', 0, ..] => return UTF_16LE,
        [0, b'<', ..] => return UTF_16BE,
        _ => {}
    }
    let declared = declared_encoding(bytes);
    if declared == Some(ISO_2022_JP) {
        return ISO_2022_JP;
    }
    let (letters, damage) = utf8_evidence(bytes);
    if damage == 0 || letters > damage {
        return UTF_8;
    }
    declared
        .filter(|&found| found != UTF_8 && found.is_ascii_compatible())
        .unwrap_or(WINDOWS_1252)
}

fn declared_encoding(bytes: &[u8]) -> Option<&'static Encoding> {
    let head = &bytes[..bytes.len().min(DECLARATION_WINDOW)];
    let label = DECLARED_CHARSET_RE.captures(head)?.get(1)?;
    Encoding::for_label(label.as_bytes())
}

fn utf8_evidence(bytes: &[u8]) -> (usize, usize) {
    bytes
        .utf8_chunks()
        .fold((0, 0), |(letters, damage), chunk| {
            (
                letters + chunk.valid().chars().filter(|ch| !ch.is_ascii()).count(),
                damage + usize::from(!chunk.invalid().is_empty()),
            )
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utf16le(text: &str) -> Vec<u8> {
        text.encode_utf16().flat_map(u16::to_le_bytes).collect()
    }

    #[test]
    fn a_western_page_keeps_its_accents_with_or_without_a_declaration() {
        let body = b"<p>Informa\xe7\xe3o \x93r\xe1pida\x94</p>";
        for head in [
            "",
            "<meta charset=iso-8859-1>",
            "<meta http-equiv=\"Content-Type\" content=\"text/html; charset=windows-1252\">",
            "<meta charset=\"utf-8\">",
        ] {
            let page = [head.as_bytes(), body].concat();
            let text = decode_markup(&page);
            assert!(text.ends_with("<p>Informação “rápida”</p>"), "{text}");
        }
    }

    #[test]
    fn the_declared_charset_is_used_for_text_that_is_not_utf8() {
        let html = b"<meta charset=\"windows-1251\"><p>\xcf\xf0\xe8\xe2\xe5\xf2</p>";
        assert!(decode_markup(html).ends_with("<p>Привет</p>"));
        let xml =
            b"<?xml version=\"1.0\" encoding=\"windows-1251\"?><p>\xcf\xf0\xe8\xe2\xe5\xf2</p>";
        assert!(decode_markup(xml).ends_with("<p>Привет</p>"));
    }

    #[test]
    fn utf16_pages_are_read_with_and_without_a_byte_order_mark() {
        let page = "<p>Ação rápida</p>";
        let plain = utf16le(page);
        let marked = [&[0xff, 0xfe], plain.as_slice()].concat();
        let big_endian: Vec<u8> = page.encode_utf16().flat_map(u16::to_be_bytes).collect();
        for bytes in [plain, marked, big_endian] {
            assert_eq!(decode_markup(&bytes), page);
        }
    }

    #[test]
    fn utf8_text_stays_utf8_despite_a_wrong_declaration_or_one_damaged_byte() {
        let mislabeled = "<meta charset=\"iso-8859-1\"><p>Ação</p>";
        assert_eq!(decode_markup(mislabeled.as_bytes()), mislabeled);
        let damaged = [
            "<p>Ação rápida é útil</p>".as_bytes(),
            b"\xff",
            "<p>Não</p>".as_bytes(),
        ]
        .concat();
        assert_eq!(
            decode_markup(&damaged),
            "<p>Ação rápida é útil</p>\u{fffd}<p>Não</p>"
        );
        assert_eq!(decode_markup("\u{feff}<p>é</p>".as_bytes()), "<p>é</p>");
    }
}
