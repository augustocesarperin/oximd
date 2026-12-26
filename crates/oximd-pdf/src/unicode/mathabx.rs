use super::tall_glyphs::EXTENSION_NAMES;

pub(super) fn glyph_names(font: &str) -> Option<[Option<&'static str>; 256]> {
    let name = font.strip_prefix("tex-").unwrap_or(font);
    let font = if name.starts_with("yhcmex") {
        "y"
    } else {
        let (font, size) = match name.strip_prefix("esint") {
            Some(size) => ("e", size),
            None => name.strip_prefix("math")?.split_at_checked(1)?,
        };
        if size.is_empty() || !size.bytes().all(|byte| byte.is_ascii_digit()) {
            return None;
        }
        font
    };
    let mut names = [None; 256];
    if font == "y" {
        for (name, extension) in names.iter_mut().zip(EXTENSION_NAMES) {
            *name = Some(extension);
        }
    }
    for line in include_str!("../../data/mathabx.txt").lines() {
        let mut fields = line.split(' ');
        if fields.next() == Some(font)
            && let (Some(code), Some(name)) = (fields.next(), fields.next())
            && let Ok(code) = u8::from_str_radix(code, 16)
        {
            names[usize::from(code)] = Some(name);
        }
    }
    names.iter().any(Option::is_some).then_some(names)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::unicode::encodings::glyph_name_to_char;
    use crate::unicode::tall_glyphs::tall_shape_of_name;

    #[test]
    fn every_code_of_the_mathabx_fonts_names_a_sign() {
        for (font, code, sign) in [
            ("tex-matha10", 0x70, '('),
            ("tex-mathb10", 0x72, '\u{2308}'),
            ("tex-mathx10", 0xB8, '\u{2211}'),
            ("esint10", 0x02, '\u{222B}'),
            ("esint10", 0x0F, '\u{2A16}'),
            ("esint10", 0x17, '\u{2233}'),
            ("esint10", 0x1C, '\u{2232}'),
            ("esint10", 0x20, '\u{2A0F}'),
            ("yhcmex", 0x00, '('),
            ("yhcmex", 0xA6, '{'),
            ("yhcmex", 0xD1, '\u{221A}'),
        ] {
            let names = glyph_names(font).expect("a font without names of its own");
            assert_eq!(names[code].and_then(glyph_name_to_char), Some(sign));
            for name in names.into_iter().flatten() {
                assert!(glyph_name_to_char(name).is_some(), "{name}");
            }
        }
    }

    #[test]
    fn the_display_size_of_an_integral_reaches_further_down() {
        let bottom = |font, code: usize| {
            let name = glyph_names(font).and_then(|names| names[code]);
            name.and_then(tall_shape_of_name).map(|shape| shape.bottom)
        };
        let of_esint = [1, 3, 5, 7, 0x0B, 0x0D, 0x0F, 0x17, 0x19, 0x1B, 0x1D, 0x1F]
            .map(|code| ("esint10", code, code + 1));
        let of_mathabx = [0xB3, 0xB4, 0xB5, 0xB6].map(|code| ("mathx10", code, code + 8));
        for (font, text, display) in of_esint.into_iter().chain(of_mathabx) {
            let (text, display) = (bottom(font, text), bottom(font, display));
            assert!(display.is_some() && display < text, "{text:?} {display:?}");
        }
    }

    #[test]
    fn a_font_named_after_mathematics_in_other_ways_is_not_mathabx() {
        for name in ["mathematica1", "mathjax_main", "matha", "tex-mathc10"] {
            assert!(glyph_names(name).is_none(), "{name}");
        }
    }
}
