use std::borrow::Cow;

use lopdf::content::{Content, Operation};

const EI_LOOKAHEAD: usize = 32;
const MAX_OPERATIONS: usize = 2_000_000;

pub(crate) struct PageOperations {
    pub operations: Vec<Operation>,
    pub inline_images: usize,
}

pub(crate) fn decode(data: &[u8]) -> Result<PageOperations, String> {
    let (bytes, inline_images) = strip_inline_images(data);
    let bytes = within_operation_limit(bytes, MAX_OPERATIONS);
    let content = Content::decode(&bytes).map_err(|err| err.to_string())?;
    Ok(PageOperations {
        operations: content.operations,
        inline_images,
    })
}

const INLINE_IMAGE_MARKER: &[u8] = b"EI";
/// An image covers the unit square, so one of a single pixel fills it. Ghostscript paints the
/// rules of a page this way.
const FILLED_UNIT_SQUARE: &[u8] = b" 0 0 1 1 re f";

fn within_operation_limit(bytes: Cow<'_, [u8]>, max: usize) -> Cow<'_, [u8]> {
    if bytes.len() / 2 <= max {
        return bytes;
    }
    let Some(end) = end_of_operation(&bytes, max) else {
        return bytes;
    };
    match bytes {
        Cow::Borrowed(data) => Cow::Borrowed(&data[..end]),
        Cow::Owned(mut data) => {
            data.truncate(end);
            Cow::Owned(data)
        }
    }
}

fn end_of_operation(data: &[u8], nth: usize) -> Option<usize> {
    let mut lexer = Lexer { data, pos: 0 };
    let mut seen = 0;
    while let Some((_, token)) = lexer.next_keyword() {
        if token[0].is_ascii_alphabetic() || matches!(token[0], b'\'' | b'"') {
            seen += 1;
            if seen == nth {
                return Some(lexer.pos);
            }
        }
    }
    None
}

fn strip_inline_images(data: &[u8]) -> (Cow<'_, [u8]>, usize) {
    if find(data, b"BI").is_none() {
        return (Cow::Borrowed(data), 0);
    }
    let mut lexer = Lexer { data, pos: 0 };
    let mut out = Vec::new();
    let mut copied = 0;
    let mut images = 0;
    while let Some((start, keyword)) = lexer.next_keyword() {
        if keyword != b"BI" {
            continue;
        }
        out.extend_from_slice(&data[copied..start]);
        out.extend_from_slice(INLINE_IMAGE_MARKER);
        images += 1;
        let image = lexer.skip_inline_image();
        if image.is_some_and(|(dictionary, _)| is_one_pixel(dictionary)) {
            out.extend_from_slice(FILLED_UNIT_SQUARE);
        }
        copied = image.map_or(data.len(), |(_, end)| end);
        lexer.pos = copied;
    }
    if images == 0 {
        return (Cow::Borrowed(data), 0);
    }
    out.extend_from_slice(&data[copied..]);
    (Cow::Owned(out), images)
}

struct Lexer<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> Lexer<'a> {
    fn next_keyword(&mut self) -> Option<(usize, &'a [u8])> {
        while let Some(&byte) = self.data.get(self.pos) {
            match byte {
                b'%' => self.skip_while(|b| b != b'\n' && b != b'\r'),
                b'(' => self.skip_literal_string(),
                b'<' if self.data.get(self.pos + 1) == Some(&b'<') => self.pos += 2,
                b'<' => {
                    self.skip_while(|b| b != b'>');
                    self.pos += 1;
                }
                b'/' => {
                    self.pos += 1;
                    self.skip_while(is_regular);
                }
                _ if !is_regular(byte) => self.pos += 1,
                _ => {
                    let start = self.pos;
                    self.skip_while(is_regular);
                    return Some((start, &self.data[start..self.pos]));
                }
            }
        }
        None
    }

    fn skip_inline_image(&mut self) -> Option<(&'a [u8], usize)> {
        let start = self.pos;
        while let Some((at, keyword)) = self.next_keyword() {
            if keyword == b"ID" {
                let data_start = self.pos + 1;
                return (data_start <= self.data.len())
                    .then(|| end_of_image_data(self.data, data_start))
                    .flatten()
                    .map(|end| (&self.data[start..at], end));
            }
        }
        None
    }

    fn skip_literal_string(&mut self) {
        let mut depth = 0usize;
        while let Some(&byte) = self.data.get(self.pos) {
            self.pos += 1;
            match byte {
                b'\\' => self.pos += 1,
                b'(' => depth += 1,
                b')' => {
                    depth -= 1;
                    if depth == 0 {
                        return;
                    }
                }
                _ => {}
            }
        }
    }

    fn skip_while(&mut self, keep: impl Fn(u8) -> bool) {
        while self.data.get(self.pos).is_some_and(|&b| keep(b)) {
            self.pos += 1;
        }
    }
}

fn is_one_pixel(dictionary: &[u8]) -> bool {
    let words: Vec<&[u8]> = dictionary
        .split(|&byte| !is_regular(byte))
        .filter(|word| !word.is_empty())
        .collect();
    let is_one = |short: &[u8], long: &[u8]| {
        words
            .windows(2)
            .any(|pair| (pair[0] == short || pair[0] == long) && pair[1] == b"1")
    };
    is_one(b"W", b"Width") && is_one(b"H", b"Height")
}

fn end_of_image_data(data: &[u8], from: usize) -> Option<usize> {
    let mut at = from;
    while let Some(offset) = find(&data[at..], b"EI") {
        let ei = at + offset;
        let end = ei + 2;
        let rest = &data[end..];
        let closes = is_whitespace(data[ei - 1])
            && rest.first().is_none_or(|&b| !is_regular(b))
            && rest
                .iter()
                .take(EI_LOOKAHEAD)
                .all(|&b| b.is_ascii_graphic() || b.is_ascii_whitespace());
        if closes {
            return Some(end);
        }
        at = ei + 1;
    }
    None
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn is_whitespace(byte: u8) -> bool {
    matches!(byte, b'\0' | b'\t' | b'\n' | b'\x0c' | b'\r' | b' ')
}

fn is_delimiter(byte: u8) -> bool {
    matches!(
        byte,
        b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
    )
}

fn is_regular(byte: u8) -> bool {
    !is_whitespace(byte) && !is_delimiter(byte)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stripped(data: &[u8]) -> (String, usize) {
        let (bytes, images) = strip_inline_images(data);
        (String::from_utf8_lossy(&bytes).into_owned(), images)
    }

    #[test]
    fn streams_without_inline_images_are_borrowed() {
        let data = b"BT (BIG) Tj ET";
        let (bytes, images) = strip_inline_images(data);
        assert!(matches!(bytes, Cow::Borrowed(_)));
        assert_eq!(images, 0);
    }

    #[test]
    fn removes_binary_image_data_up_to_the_real_end_marker() {
        let mut data = b"q BI /W 2 /H 1 /BPC 8 /CS /G ID ".to_vec();
        data.extend_from_slice(&[0x01, b' ', b'E', b'I', b' ', 0x9c, 0x00]);
        data.extend_from_slice(b"\nEI Q BT (x) Tj ET");
        assert_eq!(stripped(&data), ("q EI Q BT (x) Tj ET".to_string(), 1));
    }

    #[test]
    fn an_image_of_one_pixel_is_the_square_it_fills() {
        for size in ["/W 1 /H 1", "/Height 1/Width 1"] {
            let data = format!("q 90 0 0 .5 72 700 cm BI /IM true {size} /BPC 1 ID \0 EI Q");
            assert_eq!(
                stripped(data.as_bytes()),
                ("q 90 0 0 .5 72 700 cm EI 0 0 1 1 re f Q".to_string(), 1)
            );
        }
        for size in ["/W 1 /H 12", "/W 8 /H 1", "/H 1 /BPC 1"] {
            let data = format!("BI {size} ID \0 EI Q");
            assert_eq!(stripped(data.as_bytes()), ("EI Q".to_string(), 1));
        }
    }

    #[test]
    fn dictionary_values_and_strings_do_not_end_the_image_early() {
        let data = b"BI /F [/AHx] /D [1 0] /DP << /K -1 >> ID 00ff> EI (ID EI) Tj";
        assert_eq!(stripped(data), ("EI (ID EI) Tj".to_string(), 1));
    }

    #[test]
    fn unterminated_image_drops_the_rest_of_the_stream() {
        assert_eq!(
            stripped(b"BT ET BI /W 1 ID \x00\x01"),
            ("BT ET EI".to_string(), 1)
        );
    }

    #[test]
    fn operations_past_the_limit_are_dropped() {
        let data: &[u8] = b"q 1 0 0 1 5 5 cm Q q Q q Q";
        let kept = within_operation_limit(Cow::Borrowed(data), 3);
        assert_eq!(&*kept, b"q 1 0 0 1 5 5 cm Q");
        let short = within_operation_limit(Cow::Borrowed(b"q Q".as_slice()), 3);
        assert_eq!(&*short, b"q Q");
    }

    #[test]
    fn empty_image_data_is_handled() {
        assert_eq!(stripped(b"BI /W 0 /H 0 ID EI Q"), ("EI Q".to_string(), 1));
    }
}
