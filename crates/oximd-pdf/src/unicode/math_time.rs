use std::sync::OnceLock;

use rustc_hash::FxHashMap;

use super::GlyphLookup;
use super::encodings::glyph_name_to_char;

pub(super) fn glyph_names(doc: &lopdf::Document, dict: &lopdf::Dictionary) -> Option<GlyphLookup> {
    let font = super::font_name(doc, dict)?;
    let family = family_of(&font)?;
    let lookups: [(&str, GlyphLookup); 7] = [
        ("mi", |name| sign("mi", name)),
        ("sya", |name| sign("sya", name)),
        ("sy", |name| sign("sy", name)),
        ("exa", |name| sign("exa", name)),
        ("exe", |name| sign("exe", name)),
        ("exf", |name| sign("exf", name)),
        ("ms", |name| sign("ms", name)),
    ];
    lookups
        .into_iter()
        .find(|(name, _)| *name == family)
        .map(|(_, lookup)| lookup)
}

pub(super) fn tex_name(font: &str, name: &str) -> Option<&'static str> {
    tex_names().get(&(family_of(font)?, name)).copied()
}

fn family_of(font: &str) -> Option<&'static str> {
    let family = font.strip_prefix("mt2")?;
    let family = family.strip_prefix('b').unwrap_or(family);
    ["mi", "sya", "sy", "exa", "exe", "exf", "ms"]
        .into_iter()
        .find(|prefix| family.starts_with(prefix))
}

fn sign(family: &'static str, name: &str) -> Option<char> {
    let tex_name = tex_names().get(&(family, name)).copied();
    glyph_name_to_char(tex_name.unwrap_or(name))
}

fn tex_names() -> &'static FxHashMap<(&'static str, &'static str), &'static str> {
    static NAMES: OnceLock<FxHashMap<(&str, &str), &str>> = OnceLock::new();
    NAMES.get_or_init(|| {
        include_str!("../../data/mathtime2.txt")
            .lines()
            .filter(|line| !line.starts_with('#'))
            .filter_map(|line| {
                let (family, names) = line.split_once(' ')?;
                let (name, tex_name) = names.split_once(' ')?;
                Some(((family, name), tex_name))
            })
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_name_of_the_table_has_a_sign() {
        for ((family, name), tex_name) in tex_names() {
            assert!(
                glyph_name_to_char(tex_name).is_some(),
                "{family} {name} {tex_name}"
            );
        }
    }
}
