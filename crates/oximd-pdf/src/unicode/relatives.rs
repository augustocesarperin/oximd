//! Reads a composite font that lost its map to text as the other fonts of its name read.

use std::collections::BTreeMap;

use super::*;

type Texts = FxHashMap<u32, String>;

pub(super) struct GlyphNumbers(BTreeMap<String, Texts>);

impl GlyphNumbers {
    pub(super) fn of(doc: &Document) -> Self {
        let mut by_name: BTreeMap<String, Option<Texts>> = BTreeMap::new();
        for font in doc.objects.values().filter_map(|font| font.as_dict().ok()) {
            let (Some(name), Some(map)) = (name_of(doc, font), to_unicode_map(doc, font)) else {
                continue;
            };
            let texts = map.texts();
            let known = by_name
                .entry(name)
                .or_insert_with(|| Some(Texts::default()));
            *known = known.take().filter(|known| agree(known, &texts));
            if let Some(known) = known {
                known.extend(texts);
            }
        }
        Self(
            by_name
                .into_iter()
                .filter_map(|(name, texts)| Some((name, texts?)))
                .collect(),
        )
    }

    pub(super) fn map_for(&self, doc: &Document, font: &lopdf::Dictionary) -> Option<CMap> {
        let name = name_of(doc, font)?;
        let mut texts = self.0.get(&name)?.clone();
        for (_, other) in self
            .0
            .iter()
            .filter(|(other, _)| without_subset_tag(other) == without_subset_tag(&name))
        {
            if agree(&texts, other) && shares_a_letter(&texts, other) {
                texts.extend(other.clone());
            }
        }
        Some(CMap::from_texts(texts))
    }
}

fn name_of(doc: &Document, font: &lopdf::Dictionary) -> Option<String> {
    let name_under = |key: &[u8]| Some(String::from_utf8_lossy(name_at(doc, font, key)?));
    let encoding = name_under(b"Encoding")?;
    if name_under(b"Subtype")? != "Type0" || !encoding.starts_with("Identity") {
        return None;
    }
    let name = name_under(b"BaseFont")?;
    let of_descendant = name
        .strip_suffix(encoding.as_ref())
        .and_then(|name| name.strip_suffix('-'));
    Some(of_descendant.unwrap_or(&name).to_string())
}

fn without_subset_tag(name: &str) -> &str {
    name.split_once('+').map_or(name, |(_, name)| name)
}

fn agree(known: &Texts, other: &Texts) -> bool {
    other
        .iter()
        .all(|(number, text)| known.get(number).is_none_or(|known| known == text))
}

fn shares_a_letter(known: &Texts, other: &Texts) -> bool {
    other
        .iter()
        .any(|(number, text)| !text.trim().is_empty() && known.contains_key(number))
}
