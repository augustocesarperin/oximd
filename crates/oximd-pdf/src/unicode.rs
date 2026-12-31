mod cmap;
mod encodings;
mod keyed_symbols;
mod math_time;
mod mathabx;
mod metrics;
mod relatives;
mod tall_glyphs;
mod zapf;

use std::sync::{Arc, Mutex, OnceLock, PoisonError};

use lopdf::{Document, Object, ObjectId};
use oximd_core::MathAlphabet;
use rustc_hash::FxHashMap;

use crate::objects::{
    array_at, as_dict, as_f64, as_i64, dict_at, f64_at, i64_at, inherited, name_at, numbers_at,
    resolve,
};
use crate::standard_fonts::{StandardMetrics, standard_metrics};
use crate::stream::{decode_stream, decode_stream_up_to};
use crate::symbol_fonts::SymbolFont;
use cmap::*;
use encodings::*;
use metrics::*;
use relatives::GlyphNumbers;
use tall_glyphs::{TallShapes, is_piece_of_a_tall_sign, name_of_the_piece, tall_shapes};

pub(crate) use encodings::decode_pdf_text_string;
pub use metrics::is_monospace_font_name;
pub(crate) use tall_glyphs::{PiecePart, TallShape, TallSign, is_integral};

const FALLBACK_WIDTH: f64 = 500.0;

pub struct FontMaps {
    fonts: FxHashMap<String, Arc<Font>>,
}

#[derive(Default)]
pub(crate) struct FontCache {
    fonts: Mutex<FxHashMap<ObjectId, Arc<Font>>>,
    glyph_numbers: OnceLock<GlyphNumbers>,
    code_family: Option<u64>,
}

impl FontCache {
    pub(crate) fn with_code_family(family: u64) -> Self {
        Self {
            code_family: Some(family),
            ..Self::default()
        }
    }

    fn build(&self, doc: &Document, dict: &lopdf::Dictionary) -> Font {
        let mut font = build_font(doc, dict);
        font.style.monospace |= self.code_family == Some(font.style.family);
        if matches!(font.kind, FontKind::Composite { .. })
            && font.to_unicode.as_ref().is_none_or(CMap::is_empty)
        {
            font.to_unicode = self
                .glyph_numbers
                .get_or_init(|| GlyphNumbers::of(doc))
                .map_for(doc, dict);
        }
        font
    }

    fn font(&self, doc: &Document, id: ObjectId) -> Option<Arc<Font>> {
        if let Some(font) = self
            .fonts
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .get(&id)
        {
            return Some(Arc::clone(font));
        }
        let dict = doc.get_object(id).ok().and_then(|o| o.as_dict().ok())?;
        let mut font = self.build(doc, dict);
        if font.to_unicode.is_none()
            && matches!(
                font.kind,
                FontKind::Simple {
                    declared_encoding: true,
                    ..
                }
            )
            && name_at(doc, dict, b"BaseFont").is_some_and(|name| name.get(6) == Some(&b'+'))
            && !font.dingbats
            && font.symbols.is_none()
            && !font.style.math
        {
            font.style.unmapped_subset = Some(id);
        }
        let mut fonts = self.fonts.lock().unwrap_or_else(PoisonError::into_inner);
        Some(Arc::clone(
            fonts.entry(id).or_insert_with(|| Arc::new(font)),
        ))
    }
}

#[derive(Debug, Clone, Copy, Default)]
pub struct FontStyle {
    pub bold: bool,
    pub italic: bool,
    pub(crate) slanted: bool,
    pub(crate) symbol: bool,
    pub monospace: bool,
    pub math: bool,
    pub picture: bool,
    pub(crate) draws_its_own_glyphs: bool,
    pub family: u64,
    pub(crate) unmapped_subset: Option<ObjectId>,
}

struct Font {
    kind: FontKind,
    to_unicode: Option<CMap>,
    style: FontStyle,
    dingbats: bool,
    alphabet: Option<oximd_core::MathAlphabet>,
    symbols: Option<SymbolFont>,
    em_scale: f64,
    tall: Option<TallShapes>,
}

const FIRST_PRINTABLE_CODE: u32 = 0x20;

enum FontKind {
    Simple {
        encoding: Box<[Option<char>; 256]>,
        widths: FxHashMap<u32, f64>,
        default_width: f64,
        declared_encoding: bool,
    },
    Composite {
        widths: FxHashMap<u32, f64>,
        default_width: f64,
    },
}

impl FontMaps {
    pub(crate) fn from_page(doc: &Document, page_id: ObjectId, cache: &FontCache) -> FontMaps {
        Self::from_font_dict(doc, page_font_dict(doc, page_id), cache)
    }

    pub(crate) fn from_resources(
        doc: &Document,
        resources: &lopdf::Dictionary,
        cache: &FontCache,
    ) -> FontMaps {
        Self::from_font_dict(doc, dict_at(doc, resources, b"Font"), cache)
    }

    fn from_font_dict(
        doc: &Document,
        font_dict: Option<&lopdf::Dictionary>,
        cache: &FontCache,
    ) -> FontMaps {
        let fonts = font_dict
            .into_iter()
            .flat_map(|dict| dict.iter())
            .filter_map(|(name, value)| {
                let font = match value {
                    Object::Reference(id) => cache.font(doc, *id)?,
                    _ => Arc::new(cache.build(doc, as_dict(doc, value)?)),
                };
                Some((String::from_utf8_lossy(name).into_owned(), font))
            })
            .collect();
        FontMaps { fonts }
    }

    pub fn advance_units(&self, font: &str, code: u32) -> f64 {
        match self.fonts.get(font) {
            Some(f) => f.width(code),
            None => FALLBACK_WIDTH,
        }
    }

    pub(crate) fn em_scale(&self, font: &str) -> f64 {
        self.fonts.get(font).map_or(1.0, |font| font.em_scale)
    }

    pub fn style(&self, font: &str) -> FontStyle {
        self.fonts.get(font).map(|f| f.style).unwrap_or_default()
    }

    pub(crate) fn glyphs(&self, font: &str, raw: &[u8]) -> Vec<(u32, String)> {
        match self.fonts.get(font) {
            Some(f) => f.glyphs(raw),
            None => fallback_glyphs(raw),
        }
    }

    pub(crate) fn tall_shape(&self, font: &str, code: u32) -> Option<TallShape> {
        let shapes = self.fonts.get(font)?.tall.as_ref()?;
        *shapes.get(usize::try_from(code).ok()?)?
    }

    pub(crate) fn sets_math(&self) -> bool {
        self.fonts.values().any(|font| font.style.math)
    }

    pub(crate) fn draws_symbols(&self, font: &str) -> bool {
        self.fonts
            .get(font)
            .is_some_and(|font| font.symbols.is_some())
    }

    pub(crate) fn draws_annotations(&self, font: &str) -> bool {
        self.fonts
            .get(font)
            .is_some_and(|font| font.symbols == Some(SymbolFont::NsAnnotationsMono))
    }

    pub(crate) fn applies_word_spacing(&self, font: &str) -> bool {
        !self
            .fonts
            .get(font)
            .is_some_and(|font| matches!(font.kind, FontKind::Composite { .. }))
    }
}

impl Font {
    fn width(&self, code: u32) -> f64 {
        let (FontKind::Simple {
            widths,
            default_width,
            ..
        }
        | FontKind::Composite {
            widths,
            default_width,
            ..
        }) = &self.kind;
        widths.get(&code).copied().unwrap_or(*default_width)
    }

    fn glyphs(&self, raw: &[u8]) -> Vec<(u32, String)> {
        match &self.kind {
            FontKind::Simple { encoding, .. } => raw
                .iter()
                .map(|&b| {
                    (
                        u32::from(b),
                        self.glyph_for(u32::from(b), encoding[b as usize]),
                    )
                })
                .collect(),
            FontKind::Composite { .. } => raw
                .chunks(2)
                .map(|bytes| {
                    let code = bytes
                        .iter()
                        .fold(0u32, |code, &b| (code << 8) | u32::from(b));
                    (code, self.glyph_for(code, None))
                })
                .collect(),
        }
    }

    fn glyph_for(&self, code: u32, encoded: Option<char>) -> String {
        let glyph = self.decoded_glyph(code, encoded);
        match self.alphabet {
            Some(alphabet) => glyph.chars().map(|ch| alphabet.letter(ch)).collect(),
            None => glyph,
        }
    }

    fn decoded_glyph(&self, code: u32, encoded: Option<char>) -> String {
        if self.style.picture {
            return String::new();
        }
        if let Some(text) = self.to_unicode.as_ref().and_then(|map| map.lookup(code)) {
            return match self
                .symbols
                .and_then(|font| font.char_for_mapped_text(&text))
            {
                Some(Some(drawn)) => drawn.to_string(),
                Some(None) if self.dingbats => '\u{2022}'.to_string(),
                _ => plain_text(text),
            };
        }
        if let Some(drawn) = self.symbol_for_code(code, encoded) {
            return drawn.to_string();
        }
        if self.dingbats {
            let marker = if encoded == Some(' ') {
                ' '
            } else {
                '\u{2022}'
            };
            return marker.to_string();
        }
        match encoded {
            Some(ch) => plain_text(ch.to_string()),
            None if code < FIRST_PRINTABLE_CODE
                && matches!(
                    self.kind,
                    FontKind::Simple {
                        declared_encoding: true,
                        ..
                    }
                ) =>
            {
                String::new()
            }
            None => '\u{FFFD}'.to_string(),
        }
    }

    fn symbol_for_code(&self, code: u32, encoded: Option<char>) -> Option<char> {
        let font = self.symbols?;
        if !matches!(self.kind, FontKind::Simple { .. }) {
            return None;
        }
        let fallback = usize::try_from(code).ok().and_then(winansi_char);
        (encoded.is_none() || encoded == fallback)
            .then(|| font.char_for(code))
            .flatten()
    }
}

fn font_name(doc: &Document, dict: &lopdf::Dictionary) -> Option<String> {
    let name = String::from_utf8_lossy(name_at(doc, dict, b"BaseFont")?).to_ascii_lowercase();
    Some(name.rsplit('+').next()?.to_string())
}

fn math_alphabet_of(doc: &Document, dict: &lopdf::Dictionary) -> Option<MathAlphabet> {
    MathAlphabet::of_font(&font_name(doc, dict)?)
}

fn is_dingbat_font(doc: &Document, dict: &lopdf::Dictionary) -> bool {
    font_name(doc, dict).is_some_and(|name| {
        ["wingding", "webding", "dingbat"]
            .iter()
            .any(|family| name.contains(family))
    })
}

fn plain_text(glyph: String) -> String {
    let is_ligature = |ch| ('\u{FB00}'..='\u{FB06}').contains(&ch);
    if !glyph.contains(|ch| is_ligature(ch) || adobe_private(ch).is_some()) {
        return glyph;
    }
    let mut expanded = String::with_capacity(glyph.len());
    for ch in glyph.chars() {
        match ch {
            '\u{FB00}' => expanded.push_str("ff"),
            '\u{FB01}' => expanded.push_str("fi"),
            '\u{FB02}' => expanded.push_str("fl"),
            '\u{FB03}' => expanded.push_str("ffi"),
            '\u{FB04}' => expanded.push_str("ffl"),
            '\u{FB05}' | '\u{FB06}' => expanded.push_str("st"),
            _ => expanded.push(adobe_private(ch).unwrap_or(ch)),
        }
    }
    expanded
}

fn fallback_glyphs(raw: &[u8]) -> Vec<(u32, String)> {
    let base = winansi_base();
    raw.iter()
        .map(|&b| {
            (
                u32::from(b),
                base[b as usize].unwrap_or('\u{FFFD}').to_string(),
            )
        })
        .collect()
}

fn build_font(doc: &Document, dict: &lopdf::Dictionary) -> Font {
    let is_composite = name_at(doc, dict, b"Subtype") == Some(b"Type0");
    let to_unicode = to_unicode_map(doc, dict);
    let zapf = !is_composite && zapf::is_zapf(doc, dict);
    let mut font = if is_composite {
        build_composite(doc, dict, to_unicode)
    } else {
        build_simple(doc, dict, to_unicode, zapf)
    };
    font.dingbats = !zapf && is_dingbat_font(doc, dict);
    font.tall = (!is_composite && font.style.math)
        .then(|| tall_shapes(doc, dict))
        .flatten();
    font.alphabet = math_alphabet_of(doc, dict);
    font.symbols = name_at(doc, dict, b"BaseFont")
        .or_else(|| name_at(doc, font_descriptor(doc, dict)?, b"FontName"))
        .and_then(|name| SymbolFont::of_base_font(&String::from_utf8_lossy(name)));
    if let Some(symbols) = font.symbols
        && let Some(glyph_count) = glyphs_shown_by_number(doc, dict)
    {
        let signs = symbols.signs_in_glyph_order(glyph_count);
        if !signs.is_empty() {
            let map = font.to_unicode.get_or_insert_default();
            map.single.extend(
                signs
                    .into_iter()
                    .map(|(glyph, sign)| (glyph, (usize::MAX, sign.to_string()))),
            );
        }
    }
    font
}

fn to_unicode_map(doc: &Document, dict: &lopdf::Dictionary) -> Option<CMap> {
    let bytes = stream_bytes(doc, dict.get(b"ToUnicode").ok()?)?;
    Some(parse_cmap(&bytes))
}

fn glyphs_shown_by_number(doc: &Document, dict: &lopdf::Dictionary) -> Option<u16> {
    let encoding = name_at(doc, dict, b"Encoding")?;
    let descendant = as_dict(doc, array_at(doc, dict, b"DescendantFonts")?.first()?)?;
    let renumbered = descendant
        .get(b"CIDToGIDMap")
        .is_ok_and(|map| resolve(doc, map).as_stream().is_ok());
    if !encoding.starts_with(b"Identity") || renumbered {
        return None;
    }
    let program = stream_bytes(
        doc,
        font_descriptor(doc, descendant)?.get(b"FontFile2").ok()?,
    )?;
    let table = ttf_parser::RawFace::parse(&program, 0)
        .ok()?
        .table(ttf_parser::Tag::from_bytes(b"maxp"))?;
    Some(
        ttf_parser::maxp::Table::parse(table)?
            .number_of_glyphs
            .get(),
    )
}

fn build_simple(
    doc: &Document,
    dict: &lopdf::Dictionary,
    to_unicode: Option<CMap>,
    zapf: bool,
) -> Font {
    let mut encoding = Box::new(if zapf {
        zapf::encoding()
    } else {
        winansi_base()
    });
    let math_time = math_time::glyph_names(doc, dict);
    let name = font_name(doc, dict).unwrap_or_default();
    let sets_math = is_math_font_name(&name);
    let is_symbol_font = starts_with_any(&name, &SYMBOL_FAMILIES);
    let by_name: GlyphLookup = if zapf {
        zapf::by_name
    } else if name.starts_with("lasy") {
        latex_symbol
    } else if starts_with_any(&name, &MSAM_FAMILIES) {
        msam_glyph
    } else if starts_with_any(&name, &MSBM_FAMILIES) {
        msbm_glyph
    } else if sets_math {
        math_time.unwrap_or(math_glyph)
    } else {
        glyph_name_to_char
    };
    let declared_encoding = declares_base_encoding(doc, dict);
    if !declared_encoding
        && let Some(names) = builtin_glyph_names(doc, dict)
        && let Some(builtin) = builtin_encoding(&names, by_name)
    {
        for ((slot, glyph), name) in encoding.iter_mut().zip(builtin).zip(&names) {
            if glyph.is_some() || sets_math && name.is_some() {
                *slot = glyph;
            }
        }
    }
    let own_names = apply_encoding(doc, dict, &mut encoding, by_name);
    let mathabx = mathabx::glyph_names(&name);
    if let Some(names) = &mathabx {
        *encoding = names.map(|name| name.and_then(glyph_name_to_char));
    }
    let keyed_symbols = keyed_symbols::signs_of(&name).filter(|_| !names_signs(doc, dict));
    if let Some(signs) = keyed_symbols {
        for key in encoding.iter_mut().flatten() {
            *key = signs.get(key).copied().unwrap_or(*key);
        }
    }
    let mut to_unicode = to_unicode.filter(|map| {
        math_time.is_none()
            && mathabx.is_none()
            && keyed_symbols.is_none()
            && own_names
                .as_ref()
                .is_none_or(|codes| !maps_few_of(map, codes))
    });
    if let Some(map) = &mut to_unicode {
        for (code, &glyph) in encoding.iter().enumerate() {
            let code = code as u32;
            let (Some(ch), Some(text)) = (glyph, map.lookup(code)) else {
                continue;
            };
            let full = plain_text(ch.to_string());
            let is_cut_short = matches!(ch, '\u{FB00}'..='\u{FB06}')
                && !text.is_empty()
                && text.len() < full.len()
                && full.starts_with(&text);
            if is_cut_short || !is_symbol_font && is_the_other_phi(ch, &text) {
                map.single.insert(code, (usize::MAX, full));
            }
        }
        let names = sets_math.then(|| math_glyph_names(doc, dict, &name));
        for (code, name) in names.iter().flatten().enumerate() {
            let Some(name) = name else { continue };
            let code_text = map.lookup(code as u32);
            if let (Some(drawn), Some(mapped)) = (drawn_sign(code, name, by_name), code_text)
                && is_another_sign(name, drawn, &mapped)
            {
                map.single
                    .insert(code as u32, (usize::MAX, drawn.to_string()));
            }
        }
    }
    if let Some(codes) = &own_names {
        set_tex_ligatures(&mut encoding, codes);
    }
    if is_tex_symbol_font(doc, dict) {
        for (slot, symbol) in encoding.iter_mut().zip(TEX_SYMBOL_LOW_CODES) {
            if slot.is_none_or(char::is_whitespace) {
                *slot = Some(symbol);
            }
        }
    }

    let (mut widths, mut default_width) = simple_widths(doc, dict);
    let type3_scale = type3_width_scale(doc, dict);
    if let Some(scale) = type3_scale {
        widths.values_mut().for_each(|width| *width *= scale);
        default_width *= scale;
    }
    let em_scale = type3_scale
        .filter(|scale| !(THOUSANDTHS_MIN_SCALE..=THOUSANDTHS_MAX_SCALE).contains(scale))
        .and_then(|_| em_of_letters(&encoding, &widths))
        .unwrap_or(1.0);
    if widths.is_empty() {
        fill_missing_simple_widths(doc, dict, &encoding, &mut widths, &mut default_width);
    }
    let mut style = detect_style(doc, dict, &widths);
    let letter_widths: FxHashMap<u32, f64> = widths
        .iter()
        .filter(|(code, _)| {
            let glyph = match &to_unicode {
                Some(cmap) => cmap.lookup(**code).and_then(|text| text.chars().next()),
                None => usize::try_from(**code)
                    .ok()
                    .and_then(|code| encoding.get(code).copied().flatten()),
            };
            glyph.is_some_and(|glyph| glyph.is_ascii_alphabetic())
        })
        .map(|(code, width)| (*code, *width))
        .collect();
    style.monospace |= !style.math
        && (has_uniform_widths(&widths) || has_uniform_widths(&letter_widths))
        && standard_font_metrics(doc, dict).is_none_or(|metrics| metrics.is_fixed_pitch())
        && !declares_wider_glyphs(doc, dict, &widths);

    Font {
        kind: FontKind::Simple {
            encoding,
            widths,
            default_width,
            declared_encoding,
        },
        to_unicode,
        style,
        dingbats: false,
        alphabet: None,
        symbols: None,
        em_scale,
        tall: None,
    }
}

fn names_signs(doc: &Document, dict: &lopdf::Dictionary) -> bool {
    let is_a_sign = |name: &[u8]| {
        let number = name.strip_prefix(b"uni").or(name.strip_prefix(b"H"));
        number.is_some_and(|digits| {
            digits.len() >= 4 && digits[..4].iter().all(u8::is_ascii_hexdigit)
        })
    };
    dict_at(doc, dict, b"Encoding")
        .and_then(|encoding| array_at(doc, encoding, b"Differences"))
        .into_iter()
        .flatten()
        .any(|item| resolve(doc, item).as_name().is_ok_and(is_a_sign))
}

fn is_the_other_phi(drawn: char, mapped: &str) -> bool {
    matches!(
        (drawn, mapped),
        ('\u{03D5}', "\u{03C6}") | ('\u{03C6}', "\u{03D5}")
    )
}

const SYMBOL_FAMILIES: [&str; 2] = ["symbol", "standardsym"];
const MSAM_FAMILIES: [&str; 5] = ["msam", "txsya", "txbsya", "pxsya", "pxbsya"];
const MSBM_FAMILIES: [&str; 7] = [
    "msbm", "txsyb", "txbsyb", "txsym", "txbsym", "pxsyb", "pxbsyb",
];

fn starts_with_any(name: &str, families: &[&str]) -> bool {
    families.iter().any(|family| name.starts_with(family))
}

fn is_another_sign(name: &str, drawn: char, mapped: &str) -> bool {
    let mut chars = mapped.chars();
    let (Some(mapped), None) = (chars.next(), chars.next()) else {
        return false;
    };
    let tex = |ch: char| oximd_core::tex_of_text(ch.encode_utf8(&mut [0; 4]));
    let plain = oximd_core::unstyled_char;
    !is_piece_of_a_tall_sign(name)
        && !is_accent(drawn)
        && plain(drawn) != plain(mapped)
        && tex(drawn) != tex(mapped)
}

fn is_accent(ch: char) -> bool {
    matches!(ch, '^' | '~' | '`' | '\u{00A8}' | '\u{00AF}' | '\u{00B4}' | '\u{02C6}'..='\u{02DD}'
        | '\u{0300}'..='\u{036F}' | '\u{20D0}'..='\u{20FF}')
}

fn em_of_letters(encoding: &[Option<char>; 256], widths: &FxHashMap<u32, f64>) -> Option<f64> {
    let lowercase = |code: u32| {
        usize::try_from(code)
            .ok()
            .and_then(|code| encoding.get(code).copied().flatten())
            .is_some_and(|ch| ch.is_ascii_lowercase())
    };
    let mut sample: Vec<f64> = widths
        .iter()
        .filter(|&(&code, &width)| lowercase(code) && width > 0.0)
        .map(|(_, &width)| width)
        .collect();
    if sample.len() < MIN_LETTERS_FOR_EM {
        sample = widths
            .values()
            .copied()
            .filter(|&width| width > 0.0)
            .collect();
    }
    if sample.len() < MIN_LETTERS_FOR_EM {
        return None;
    }
    sample.sort_by(f64::total_cmp);
    let median = *sample.get(sample.len() / 2)?;
    Some(median / LETTER_WIDTH_THOUSANDTHS)
}

const THOUSANDTHS_MIN_SCALE: f64 = 0.5;
const THOUSANDTHS_MAX_SCALE: f64 = 2.0;
const MIN_LETTERS_FOR_EM: usize = 3;
const LETTER_WIDTH_THOUSANDTHS: f64 = 500.0;

/// TeX's text fonts hold ff, fi, fl, ffi and ffl at 11 to 15 in OT1 and at 27 to 31 in T1: a font
/// with glyphs at the first codes is read as OT1, one with glyphs only at the second as T1.
fn set_tex_ligatures(encoding: &mut [Option<char>; 256], codes: &[u32]) {
    const LIGATURES: [char; 5] = ['\u{FB00}', '\u{FB01}', '\u{FB02}', '\u{FB03}', '\u{FB04}'];
    let holds = |first: u32| codes.iter().any(|code| (first..first + 5).contains(code));
    let Some(first) = [0x0B, 0x1B].into_iter().find(|&first| holds(first)) else {
        return;
    };
    for (slot, ligature) in encoding[first as usize..][..5].iter_mut().zip(LIGATURES) {
        slot.get_or_insert(ligature);
    }
}

fn maps_few_of(map: &CMap, codes: &[u32]) -> bool {
    codes
        .iter()
        .filter(|&&code| map.lookup(code).is_some())
        .count()
        * 2
        < codes.len()
}

fn build_composite(doc: &Document, dict: &lopdf::Dictionary, to_unicode: Option<CMap>) -> Font {
    let descendant =
        array_at(doc, dict, b"DescendantFonts").and_then(|fonts| as_dict(doc, fonts.first()?));

    let (widths, default_width, style) = match descendant {
        Some(cid) => {
            let (w, dw) = composite_widths(doc, cid);
            let style = detect_style(doc, cid, &w);
            (w, dw, style)
        }
        None => (FxHashMap::default(), 1000.0, FontStyle::default()),
    };

    Font {
        kind: FontKind::Composite {
            widths,
            default_width,
        },
        to_unicode,
        style,
        dingbats: false,
        alphabet: None,
        symbols: None,
        em_scale: 1.0,
        tall: None,
    }
}

fn font_descriptor<'a>(
    doc: &'a Document,
    dict: &'a lopdf::Dictionary,
) -> Option<&'a lopdf::Dictionary> {
    dict_at(doc, dict, b"FontDescriptor")
}

pub(crate) fn page_resources(doc: &Document, page_id: ObjectId) -> Option<&lopdf::Dictionary> {
    inherited(doc, page_id, |node| dict_at(doc, node, b"Resources"))
}

fn page_font_dict(doc: &Document, page_id: ObjectId) -> Option<&lopdf::Dictionary> {
    inherited(doc, page_id, |node| {
        dict_at(doc, dict_at(doc, node, b"Resources")?, b"Font")
    })
}

fn stream_bytes(doc: &Document, obj: &Object) -> Option<Vec<u8>> {
    resolve(doc, obj)
        .as_stream()
        .ok()
        .map(|stream| decode_stream_up_to(doc, stream, MAX_CMAP_BYTES).bytes)
}

#[cfg(test)]
mod tests;
