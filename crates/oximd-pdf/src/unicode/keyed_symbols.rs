use std::sync::OnceLock;

use rustc_hash::FxHashMap;

type Signs = FxHashMap<char, char>;

pub(super) fn signs_of(font: &str) -> Option<&'static Signs> {
    fonts()
        .iter()
        .find(|(family, _)| font.starts_with(family))
        .map(|(_, signs)| signs)
}

fn fonts() -> &'static [(&'static str, Signs)] {
    static FONTS: OnceLock<Vec<(&str, Signs)>> = OnceLock::new();
    FONTS.get_or_init(|| {
        include_str!("../../data/keyed_symbols.txt")
            .lines()
            .filter(|line| !line.starts_with('#'))
            .filter_map(|line| line.split_once(' '))
            .map(|(family, groups)| (family, groups.split(' ').flat_map(signs_in).collect()))
            .collect()
    })
}

fn signs_in(group: &str) -> impl Iterator<Item = (char, char)> {
    let mut chars = group.chars();
    let sign = chars.next();
    chars.filter_map(move |key| Some((key, sign?)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keys_of_a_symbol_font_draw_signs() {
        for (font, key, sign) in [
            ("pearsonmathpro02", '6', '<'),
            ("pearsonmathpro02", '#', '\u{22C5}'),
            ("pearsonmathpro02", '\u{2026}', '\u{2264}'),
            ("pearsonmathpro01", 'l', '\u{03BB}'),
            ("pearsonmathpro15", 'b', '{'),
            ("pearsonmathpro20", 'A', '\u{221A}'),
            ("mathematicalpiltstd-1", '5', '='),
            ("mathematicalpiltstd-6", 'R', '\u{211D}'),
        ] {
            let signs = signs_of(font).expect("a font without signs of its own");
            assert_eq!(signs.get(&key), Some(&sign), "{font} {key}");
        }
    }

    #[test]
    fn other_fonts_keep_their_letters() {
        for font in [
            "mathematicalpi-one",
            "mathematicalpiltstd",
            "timesltpro-roman",
        ] {
            assert!(signs_of(font).is_none(), "{font}");
        }
    }
}
