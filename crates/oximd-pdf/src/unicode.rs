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
mod tests {
    use super::*;

    #[test]
    fn a_short_uni_glyph_name_with_a_wide_character_is_not_a_code_point() {
        assert_eq!(super::glyph_name_to_char("uniab\u{FFFD}"), None);
        assert_eq!(super::glyph_name_to_char("uni0041"), Some('A'));
    }

    #[test]
    fn glyph_names_of_tex_mathematica_and_callout_fonts_resolve() {
        assert_eq!(glyph_name_to_char("barex"), Some('|'));
        assert_eq!(glyph_name_to_char("bardblex"), Some('‖'));
        assert_eq!(glyph_name_to_char("planckover2pi1"), Some('\u{210F}'));
        assert_eq!(glyph_name_to_char("supersetnoteql"), Some('\u{228B}'));
        assert_eq!(glyph_name_to_char("LParen1"), Some('('));
        assert_eq!(glyph_name_to_char("RBracket1"), Some(']'));
        assert_eq!(glyph_name_to_char("RAngleBracket1"), Some('\u{27E9}'));
        assert_eq!(glyph_name_to_char("CapPhi"), Some('\u{03A6}'));
        assert_eq!(glyph_name_to_char("Equal"), Some('='));
        assert_eq!(glyph_name_to_char("PlusMinus"), Some('\u{00B1}'));
        assert_eq!(glyph_name_to_char("Slash1"), Some('/'));
        assert_eq!(glyph_name_to_char("UpArrow"), Some('\u{2191}'));
        assert_eq!(glyph_name_to_char("ScriptF"), Some('\u{2131}'));
        assert_eq!(glyph_name_to_char("SolidCircle"), Some('\u{25CF}'));
        assert_eq!(glyph_name_to_char("oneinv"), Some('\u{2776}'));
        assert_eq!(glyph_name_to_char("circle6"), Some('\u{2465}'));
        assert_eq!(glyph_name_to_char("G51"), None);
        assert_eq!(glyph_name_to_char("BD"), None);
    }

    #[test]
    fn what_adobe_keeps_in_the_private_area_reads_as_the_character_it_stands_for() {
        let cases = [
            ("Asmall", 'a'),
            ("Eacutesmall", 'é'),
            ("OEsmall", 'œ'),
            ("ampersandsmall", '&'),
            ("nineoldstyle", '9'),
            ("dollaroldstyle", '$'),
            ("parenlefttp", '⎛'),
            ("braceleftmid", '⎨'),
            ("bracketrightbt", '⎦'),
        ];
        for (name, ch) in cases {
            assert_eq!(glyph_name_to_char(name), Some(ch), "{name}");
        }
        let plain = |text: &str| plain_text(text.to_string());
        assert_eq!(plain("\u{F763}\u{F761}\u{F774}\u{F7E9}"), "caté");
        assert_eq!(plain("\u{F731}\u{F739}\u{F7A2}"), "19¢");
        assert_eq!(plain("\u{F8EB}\u{F8EF}\u{F8FE}"), "⎛⎢⎭");
        assert_eq!(
            plain("\u{F700}\u{F0A7}\u{E001}"),
            "\u{F700}\u{F0A7}\u{E001}"
        );
    }

    #[test]
    fn glyph_names_of_formula_fonts_resolve_to_the_signs_they_draw() {
        let cases = [
            ("H9004", 'Δ'),
            ("H9011", 'Λ'),
            ("H9251", 'α'),
            ("H9268", 'σ'),
            ("H9270", 'τ'),
            ("H9275", 'ω'),
            ("H11002", '\u{2212}'),
            ("H11032", '\u{2032}'),
            ("H11350", '≥'),
            ("dotnosp", '\u{2D9}'),
            ("circumflexnosp3char", '\u{2C6}'),
            ("vertellipsis", '⋮'),
            ("equalx", '='),
            ("arrowhookleft", '↪'),
        ];
        for (name, ch) in cases {
            assert_eq!(glyph_name_to_char(name), Some(ch), "{name}");
        }
        assert_eq!(glyph_name_to_char("H9276"), None);
        assert_eq!(glyph_name_to_char("a49"), None);
    }

    #[test]
    fn the_symbol_font_of_latex_names_its_signs_by_their_codes() {
        let text = |base_font: &str| -> String {
            let names = ["a49", "a59", "a60", "a61", "a50"];
            let mut differences = vec![Object::Integer(2)];
            differences.extend(names.map(|name| Object::Name(name.into())));
            let mut encoding = lopdf::Dictionary::new();
            encoding.set("Differences", differences);
            let mut dict = lopdf::Dictionary::new();
            dict.set("Subtype", Object::Name(b"Type1".to_vec()));
            dict.set("BaseFont", Object::Name(base_font.into()));
            dict.set("Encoding", Object::Dictionary(encoding));
            build_font(&Document::new(), &dict)
                .glyphs(&[2, 3, 4, 5, 6])
                .into_iter()
                .map(|(_, glyph)| glyph)
                .collect()
        };
        assert_eq!(text("ABCDEF+LASY10"), "⋈⇝⊏⊐□");
        assert_eq!(text("ABCDEF+Euler"), "\u{FFFD}".repeat(5));
    }

    #[test]
    fn a_code_named_notdef_where_the_space_stands_still_spaces_the_words() {
        let mut encoding = winansi_base();
        let mut differences = lopdf::Dictionary::new();
        differences.set(
            "Differences",
            vec![
                lopdf::Object::Integer(32),
                lopdf::Object::Name(b".notdef".to_vec()),
                lopdf::Object::Integer(65),
                lopdf::Object::Name(b".notdef".to_vec()),
            ],
        );
        apply_differences(
            &Document::new(),
            &differences,
            &mut encoding,
            false,
            glyph_name_to_char,
        );
        assert_eq!(encoding[32], Some(' '));
        assert_eq!(encoding[65], None);
    }

    #[test]
    fn winansi_decodes_ascii_and_specials() {
        let t = winansi_base();
        assert_eq!(t[b'A' as usize], Some('A'));
        assert_eq!(t[0x80], Some('€'));
        assert_eq!(t[0x92], Some('’'));
        assert_eq!(t[0x00], None);
    }

    #[test]
    fn glyph_names_resolve() {
        assert_eq!(glyph_name_to_char("A"), Some('A'));
        assert_eq!(glyph_name_to_char("space"), Some(' '));
        assert_eq!(glyph_name_to_char("fi"), Some('\u{FB01}'));
        assert_eq!(glyph_name_to_char("uni00E9"), Some('é'));
        assert_eq!(glyph_name_to_char("a.sc"), Some('a'));
        assert_eq!(glyph_name_to_char("eacute"), Some('é'));
        assert_eq!(glyph_name_to_char("Ccedilla.sc"), Some('Ç'));
        assert_eq!(glyph_name_to_char("afii10017"), Some('А'));
        assert_eq!(glyph_name_to_char("germandbls"), Some('ß'));
        assert_eq!(glyph_name_to_char("sfthyphen"), Some('-'));
        assert_eq!(glyph_name_to_char(".notdef"), None);
    }

    #[test]
    fn tex_math_extension_glyph_names_resolve_to_their_symbols() {
        let cases = [
            ("integraltext", '∫'),
            ("integraldisplay", '∫'),
            ("summationtext", '∑'),
            ("summationdisplay", '∑'),
            ("productdisplay", '∏'),
            ("contintegraldisplay", '∮'),
            ("uniondisplay", '⋃'),
            ("intersectiontext", '⋂'),
            ("parenleftbig", '('),
            ("parenrightBig", ')'),
            ("bracketleftbigg", '['),
            ("bracketrightBigg", ']'),
            ("braceleftbigg", '{'),
            ("angbracketleftBig", '⟨'),
            ("floorleftbig", '⌊'),
            ("ceilingrightBigg", '⌉'),
            ("radicalbig", '√'),
            ("hatwide", '^'),
            ("tildewidest", '~'),
        ];
        for (name, symbol) in cases {
            assert_eq!(glyph_name_to_char(name), Some(symbol), "{name}");
        }
    }

    #[test]
    fn tex_glyph_names_the_adobe_list_lacks_resolve_to_their_symbols() {
        let cases = [
            ("prime", '\u{2032}'),
            ("epsilon1", '\u{03F5}'),
            ("rho1", '\u{03F1}'),
            ("lscript", '\u{2113}'),
            ("angbracketleft", '\u{27E8}'),
            ("lessmuch", '\u{226A}'),
            ("similarequal", '\u{2243}'),
            ("vextendsingle", '|'),
            ("vextenddouble", '‖'),
            ("bardbl", '\u{2016}'),
            ("latticetop", '\u{22A4}'),
            ("top", '\u{22A4}'),
            ("bot", '\u{22A5}'),
            ("follows", '\u{227B}'),
            ("square", '\u{25A1}'),
            ("lessorequalslant", '\u{2A7D}'),
            ("notexistential", '\u{2204}'),
        ];
        for (name, symbol) in cases {
            assert_eq!(glyph_name_to_char(name), Some(symbol), "{name}");
        }
    }

    #[test]
    fn a_stray_closing_paren_does_not_stall_the_tokenizer() {
        let src = b"beginbfchar ) <41> <0042> endbfchar";
        assert_eq!(tokenize_cmap(src).len(), 4);
        assert_eq!(parse_cmap(src).lookup(0x41).as_deref(), Some("B"));
    }

    #[test]
    fn only_the_tex_libertine_alternate_maps_italic_de_to_latin_g() {
        for (name, expected) in [
            ("TeX-fxlri-7alt-libertinealt-0", "g"),
            ("TeX-fxlri-cyrillic-0", "д"),
            ("Ordinary", "д"),
        ] {
            let src =
                format!("/CMapName /{name} def beginbfchar <67> <0434> <68> <0434> endbfchar");
            let cmap = parse_cmap(src.as_bytes());
            assert_eq!(cmap.lookup(0x67).as_deref(), Some(expected));
            assert_eq!(cmap.lookup(0x68).as_deref(), Some("д"));
        }
    }

    #[test]
    fn cmap_bfchar_and_bfrange() {
        let src = b"begincodespacerange <00> <FF> endcodespacerange \
            beginbfchar <41> <0041> endbfchar \
            beginbfrange <42> <44> <0042> endbfrange";
        let cmap = parse_cmap(src);
        assert_eq!(cmap.lookup(0x41).as_deref(), Some("A"));
        assert_eq!(cmap.lookup(0x42).as_deref(), Some("B"));
        assert_eq!(cmap.lookup(0x44).as_deref(), Some("D"));
        assert_eq!(cmap.lookup(0x45), None);
    }

    #[test]
    fn a_later_entry_overrides_a_range_that_runs_too_far() {
        let src = b"beginbfrange <01ff> <02ff> <007b> <0231> <0231> <0020> endbfrange \
            beginbfchar <022c> <002d> endbfchar";
        let cmap = parse_cmap(src);
        assert_eq!(cmap.lookup(0x0231).as_deref(), Some(" "));
        assert_eq!(cmap.lookup(0x022c).as_deref(), Some("-"));
        assert_eq!(cmap.lookup(0x0200).as_deref(), Some("|"));
    }

    #[test]
    fn a_range_after_a_char_entry_wins_where_they_overlap() {
        let src = b"beginbfchar <42> <0058> endbfchar beginbfrange <41> <43> <0061> endbfrange";
        assert_eq!(parse_cmap(src).lookup(0x42).as_deref(), Some("b"));
    }

    #[test]
    fn a_named_ligature_completes_only_a_truncated_unicode_prefix() {
        use lopdf::{Stream, dictionary};
        let mut doc = Document::new();
        let cmap = doc.add_object(Stream::new(
            dictionary! {},
            b"3 beginbfchar <02> <0066> <03> <0066> <04> <0058> endbfchar \
              1 beginbfrange <05> <05> <00660066> endbfrange"
                .to_vec(),
        ));
        let dict = dictionary! {
            "Subtype" => "Type1", "ToUnicode" => cmap,
            "Encoding" => dictionary! {
                "Differences" => vec![2.into(), "fi".into(), "fl".into(), "fi".into(), "ffi".into()]
            },
        };
        let font = build_font(&doc, &dict);
        assert_eq!(
            font.glyphs(&[2, 3, 4, 5])
                .into_iter()
                .map(|(_, s)| s)
                .collect::<String>(),
            "fiflXffi"
        );
    }

    #[test]
    fn type3_annotation_font_identifies_the_disc_not_just_the_digit() {
        use lopdf::{Stream, dictionary};
        let mut doc = Document::new();
        let cmap = doc.add_object(Stream::new(
            dictionary! {},
            b"1 beginbfchar <12> <0033> endbfchar".to_vec(),
        ));
        let mut font = dictionary! {
            "Subtype" => "Type3", "ToUnicode" => cmap,
            "FontDescriptor" => dictionary! { "FontName" => "ABCDEF+NSAnnotations-Mono" },
        };
        assert_eq!(build_font(&doc, &font).glyphs(&[18])[0].1, "❸");
        font.set(
            "FontDescriptor",
            dictionary! { "FontName" => "ABCDEF+NSAnnotations500-Mono" },
        );
        assert_eq!(build_font(&doc, &font).glyphs(&[18])[0].1, "❸");
        font.set(
            "FontDescriptor",
            dictionary! { "FontName" => "ABCDEF+Courier" },
        );
        assert_eq!(build_font(&doc, &font).glyphs(&[18])[0].1, "3");
    }

    #[test]
    fn zapf_dingbats_respects_embedded_names_differences_and_unicode() {
        use lopdf::{Stream, dictionary};

        let mut doc = Document::new();
        let mut dict = dictionary! { "Subtype" => "Type1", "BaseFont" => "ABCDEF+Dingbats" };
        let read = |doc: &Document, dict: &lopdf::Dictionary, bytes: &[u8]| -> String {
            build_font(doc, dict)
                .glyphs(bytes)
                .into_iter()
                .map(|(_, s)| s)
                .collect()
        };
        assert_eq!(read(&doc, &dict, b"3 7"), "✓ ✗");
        let program = doc.add_object(Stream::new(
            dictionary! {},
            b"/Encoding 256 array dup 65 /a23 put dup 66 /a19 put def".to_vec(),
        ));
        dict.set("FontDescriptor", dictionary! { "FontFile" => program });
        assert_eq!(read(&doc, &dict, b"AB"), "✗✓");
        dict.set("Encoding", dictionary! { "Differences" => vec![Object::Integer(65),Object::Name(b"a19".to_vec())] });
        assert_eq!(read(&doc, &dict, b"AB"), "✓✓");
        dict.set(
            "ToUnicode",
            doc.add_object(Stream::new(
                dictionary! {},
                b"1 beginbfchar <41> <2718> endbfchar".to_vec(),
            )),
        );
        assert_eq!(read(&doc, &dict, b"AB"), "✘✓");
    }

    #[test]
    fn a_letter_names_the_dingbat_drawn_at_its_code() {
        use lopdf::dictionary;

        let names = |names: [&str; 3]| {
            let mut differences = vec![Object::Integer(65)];
            differences.extend(names.map(|name| Object::Name(name.into())));
            dictionary! {
                "Subtype" => "Type1",
                "BaseFont" => "ABCDEF+ZapfDingbats",
                "Encoding" => dictionary! { "Differences" => differences },
            }
        };
        let drawn = |dict: &lopdf::Dictionary| -> String {
            build_font(&Document::new(), dict)
                .glyphs(b"ABC")
                .into_iter()
                .map(|(_, glyph)| glyph)
                .collect()
        };
        assert_eq!(drawn(&names(["n", "space", "l"])), "■ ●");
        assert_eq!(drawn(&names(["a73", "uni27A2", "three"])), "■➢✓");
    }

    #[test]
    fn a_font_has_no_width_beyond_its_last_character() {
        let last = i64::from(u16::MAX);
        let widths_of = |entries: Vec<Object>| {
            let font = lopdf::dictionary! { "W" => entries };
            composite_widths(&Document::new(), &font).0
        };
        let list = vec![
            Object::Integer(400),
            Object::Integer(500),
            Object::Integer(600),
        ];

        let widths = widths_of(vec![(last - 1).into(), list.into()]);
        assert_eq!((widths.len(), widths[&u32::from(u16::MAX)]), (2, 500.0));
        let widths = widths_of(vec![last.into(), i64::from(u32::MAX).into(), 700.into()]);
        assert_eq!((widths.len(), widths[&u32::from(u16::MAX)]), (1, 700.0));
    }

    #[test]
    fn the_widths_of_the_letters_may_stand_in_another_object() {
        use lopdf::dictionary;

        let mut doc = Document::new();
        let widths = doc.add_object(vec![Object::Integer(250), Object::Integer(610)]);
        let descendant = dictionary! {
            "Subtype" => "CIDFontType0",
            "W" => vec![Object::Integer(3), widths.into()],
        };
        let font = dictionary! {
            "Subtype" => "Type0",
            "Encoding" => "Identity-H",
            "DescendantFonts" => vec![descendant.into()],
        };
        let font = build_font(&doc, &font);
        assert_eq!([font.width(3), font.width(4)], [250.0, 610.0]);
    }

    #[test]
    fn a_whole_symbol_font_is_read_by_the_place_of_its_glyphs() {
        use lopdf::{Stream, dictionary};

        let read = |name: &str, glyph_count: u16, map: &str, codes: &[u8]| -> String {
            let mut program = vec![0, 1, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0];
            program.extend(b"maxp");
            program.extend([0, 0, 0, 0, 0, 0, 0, 28, 0, 0, 0, 6]);
            program.extend([0, 0, 0x50, 0]);
            program.extend(glyph_count.to_be_bytes());
            let mut doc = Document::new();
            let program = doc.add_object(Stream::new(dictionary! {}, program));
            let map = format!("1 beginbfchar {map} endbfchar").into_bytes();
            let map = doc.add_object(Stream::new(dictionary! {}, map));
            let descendant = dictionary! {
                "Subtype" => "CIDFontType2",
                "CIDToGIDMap" => "Identity",
                "FontDescriptor" => dictionary! { "FontFile2" => program },
            };
            let font = dictionary! {
                "Subtype" => "Type0",
                "BaseFont" => name,
                "Encoding" => "Identity-H",
                "DescendantFonts" => vec![descendant.into()],
                "ToUnicode" => map,
            };
            let glyphs = build_font(&doc, &font).glyphs(codes);
            glyphs.into_iter().map(|(_, glyph)| glyph).collect()
        };
        let a_mac_letter = "<0083> <00DF>";
        assert_eq!(
            read("ABCDEF+Wingdings", 226, a_mac_letter, &[0, 0x83, 0, 0x6E]),
            "▪➊"
        );
        let its_own_number = "<0083> <0083>";
        assert_eq!(
            read("ABCDEF+Wingdings2", 220, its_own_number, &[0, 0x83]),
            "◾"
        );
        assert_eq!(read("ABCDEF+Wingdings", 4, "<0003> <F0A7>", &[0, 3]), "▪");
    }

    #[test]
    fn math_time_names_tell_the_place_of_a_sign_and_not_the_sign() {
        use lopdf::{Stream, dictionary};

        let read = |name: &str, glyphs: &[&str]| -> String {
            let mut doc = Document::new();
            let map = b"1 beginbfrange <01> <07> <0043> endbfrange".to_vec();
            let map = doc.add_object(Stream::new(dictionary! {}, map));
            let mut differences = vec![Object::Integer(1)];
            differences.extend(glyphs.iter().map(|&name| Object::Name(name.into())));
            let font = dictionary! {
                "Subtype" => "Type1",
                "BaseFont" => name,
                "Encoding" => dictionary! { "Differences" => differences },
                "ToUnicode" => map,
            };
            let codes: Vec<u8> = (1..).take(glyphs.len()).collect();
            let glyphs = build_font(&doc, &font).glyphs(&codes);
            glyphs.into_iter().map(|(_, glyph)| glyph).collect()
        };
        assert_eq!(
            read(
                "ABCDEF+MT2MIT",
                &["n", "OE", "ogonek", "c141", "semicolon", "period", "slash"]
            ),
            "n[α],()"
        );
        assert_eq!(
            read("ABCDEF+MT2SYF", &["SI", "C", "D", "NUL", "two"]),
            "•+=−∈"
        );
        assert_eq!(read("ABCDEF+MT2EXA", &["NUL", "P", "space"]), "(∑(");
        assert_eq!(read("ABCDEF+MT2MST", &["A", "TAB"]), "𝒜ℐ");
    }

    #[test]
    fn a_font_that_lost_its_map_reads_as_the_fonts_of_its_name() {
        use lopdf::{Stream, dictionary};

        let read = |lost: &str, others: &[(&str, &str)]| -> String {
            let mut doc = Document::new();
            let mut font = |name: &str, map: Object| {
                doc.add_object(dictionary! {
                    "Subtype" => "Type0",
                    "BaseFont" => name,
                    "Encoding" => "Identity-H",
                    "ToUnicode" => map,
                })
            };
            let lost = font(lost, Object::Null);
            let maps: Vec<Object> = others
                .iter()
                .map(|(_, map)| {
                    let map = format!("1 beginbfchar {map} endbfchar").into_bytes();
                    Object::Stream(Stream::new(dictionary! {}, map))
                })
                .collect();
            for ((name, _), map) in others.iter().zip(maps) {
                font(name, map);
            }
            let font = FontCache::default().font(&doc, lost).unwrap();
            let glyphs = font.glyphs(&[0, 1, 0, 2, 0, 3]);
            glyphs.into_iter().map(|(_, glyph)| glyph).collect()
        };
        let (cat, cow) = ("<01> <0063> <02> <0061>", "<01> <0063> <02> <006F>");

        assert_eq!(read("Arial-Identity-H", &[("Arial", cat)]), "ca\u{FFFD}");
        assert_eq!(read("ABCDEF+Arial", &[("ABCDEF+Arial", cat)]), "ca\u{FFFD}");
        let other_subset = ("GHIJKL+Arial", "<02> <0061> <03> <0074>");
        assert_eq!(
            read("ABCDEF+Arial", &[("ABCDEF+Arial", cat), other_subset]),
            "cat"
        );
        assert_eq!(
            read("ABCDEF+Arial", &[("ABCDEF+Arial", cow), other_subset]),
            "co\u{FFFD}"
        );
        let unread = "\u{FFFD}\u{FFFD}\u{FFFD}";
        assert_eq!(read("ABCDEF+Arial", &[other_subset]), unread);
        assert_eq!(read("Arial", &[("Arial", cat), ("Arial", cow)]), unread);
        assert_eq!(read("Arial", &[("Courier", cat)]), unread);
    }

    #[test]
    fn unnamed_dingbats_become_bullets_and_unnamed_text_stays_flagged() {
        let font = |dingbats| Font {
            kind: FontKind::Composite {
                widths: FxHashMap::default(),
                default_width: 1000.0,
            },
            to_unicode: None,
            style: FontStyle::default(),
            dingbats,
            alphabet: None,
            symbols: None,
            em_scale: 1.0,
            tall: None,
        };
        let text = |font: &Font| -> String {
            font.glyphs(&[0, 0x7A])
                .into_iter()
                .map(|(_, g)| g)
                .collect()
        };
        assert_eq!(text(&font(true)), "\u{2022}");
        assert_eq!(text(&font(false)), "\u{FFFD}");

        let mut dict = lopdf::Dictionary::new();
        dict.set(
            "BaseFont",
            Object::Name(b"MMKCFM+Wingdings-Regular".to_vec()),
        );
        assert!(is_dingbat_font(&Document::new(), &dict));
        dict.set("BaseFont", Object::Name(b"ABCDEF+Times-Roman".to_vec()));
        assert!(!is_dingbat_font(&Document::new(), &dict));
    }

    #[test]
    fn symbol_font_codes_mapped_to_private_use_read_as_what_the_font_draws() {
        let font = |symbols, dingbats| Font {
            kind: FontKind::Composite {
                widths: FxHashMap::default(),
                default_width: 1000.0,
            },
            to_unicode: Some(parse_cmap(
                b"6 beginbfchar <0001> <F075> <0002> <F0B7> <0003> <F061> \
                  <0004> <F0FC> <0005> <F0FA> <0006> <00A7> endbfchar",
            )),
            style: FontStyle::default(),
            dingbats,
            alphabet: None,
            symbols,
            em_scale: 1.0,
            tall: None,
        };
        let glyph = |font: &Font, code: u8| -> String {
            font.glyphs(&[0, code])
                .into_iter()
                .map(|(_, g)| g)
                .collect()
        };
        let wingdings_2 = font(Some(SymbolFont::Wingdings2), true);
        assert_eq!(glyph(&wingdings_2, 1), "\u{2776}");
        assert_eq!(glyph(&wingdings_2, 5), "\u{2022}");
        let wingdings = font(Some(SymbolFont::Wingdings), true);
        assert_eq!(glyph(&wingdings, 4), "\u{2713}");
        assert_eq!(glyph(&wingdings, 6), "\u{25AA}");
        let symbol = font(Some(SymbolFont::Symbol), false);
        assert_eq!(glyph(&symbol, 2), "\u{2022}");
        assert_eq!(glyph(&symbol, 3), "\u{3B1}");
        assert_eq!(glyph(&symbol, 6), "\u{A7}");
        let icons = font(None, false);
        assert_eq!(glyph(&icons, 1), "\u{F075}");
    }

    #[test]
    fn a_symbol_font_without_a_character_map_reads_its_codes_through_its_table() {
        let font = |symbols, dingbats, encoding: Box<[Option<char>; 256]>| Font {
            kind: FontKind::Simple {
                encoding,
                widths: FxHashMap::default(),
                default_width: 1000.0,
                declared_encoding: false,
            },
            to_unicode: None,
            style: FontStyle::default(),
            dingbats,
            alphabet: None,
            symbols,
            em_scale: 1.0,
            tall: None,
        };
        let text = |font: &Font, raw: &[u8]| -> String {
            font.glyphs(raw).into_iter().map(|(_, g)| g).collect()
        };
        let mut builtin = Box::new(winansi_base());
        builtin[0x61] = Some('\u{3B1}');
        let symbol = font(Some(SymbolFont::Symbol), false, builtin);
        assert_eq!(text(&symbol, b"ab"), "\u{3B1}\u{3B2}");
        let wingdings = font(Some(SymbolFont::Wingdings), true, Box::new(winansi_base()));
        assert_eq!(text(&wingdings, b"\xFC \xFF"), "\u{2713} \u{2022}");
        let plain = font(None, false, Box::new(winansi_base()));
        assert_eq!(text(&plain, b"ab"), "ab");
    }

    #[test]
    fn a_control_code_a_standard_encoding_leaves_undefined_draws_nothing() {
        let font = |declared_encoding| Font {
            kind: FontKind::Simple {
                encoding: Box::new(winansi_base()),
                widths: FxHashMap::default(),
                default_width: 1000.0,
                declared_encoding,
            },
            to_unicode: None,
            style: FontStyle::default(),
            dingbats: false,
            alphabet: None,
            symbols: None,
            em_scale: 1.0,
            tall: None,
        };
        let text = |declared, raw: &[u8]| -> String {
            font(declared)
                .glyphs(raw)
                .into_iter()
                .map(|(_, g)| g)
                .collect()
        };

        assert_eq!(text(true, b"\x00T\x00h\x00i\x00s"), "This");
        assert_eq!(text(true, b"a\x81b"), "a\u{FFFD}b");
        assert_eq!(text(false, b"bu\x0Bered"), "bu\u{FFFD}ered");
    }

    #[test]
    fn a_font_that_names_its_glyphs_itself_reads_its_codes_as_letters() {
        let mut doc = Document::with_version("1.5");
        let mut map = |entries: &[u8]| {
            doc.add_object(lopdf::Stream::new(
                lopdf::Dictionary::new(),
                entries.to_vec(),
            ))
        };
        let made_from_names = map(b"1 beginbfrange <63> <63> <000D> endbfrange");
        let whole = map(b"1 beginbfrange <61> <63> <0078> endbfrange");
        let named = |first: i64, names: &[&str]| -> Vec<Object> {
            let names = names
                .iter()
                .map(|name| Object::Name(name.as_bytes().to_vec()));
            [Object::Integer(first)].into_iter().chain(names).collect()
        };
        let read = |subtype: &[u8], to_unicode: ObjectId, differences: Vec<Object>, raw: &[u8]| {
            let mut encoding = lopdf::Dictionary::new();
            encoding.set("BaseEncoding", Object::Name(b"WinAnsiEncoding".to_vec()));
            encoding.set("Differences", differences);
            let mut dict = lopdf::Dictionary::new();
            dict.set("Subtype", Object::Name(subtype.to_vec()));
            dict.set("Encoding", Object::Dictionary(encoding));
            dict.set("ToUnicode", Object::Reference(to_unicode));
            build_font(&doc, &dict)
                .glyphs(raw)
                .into_iter()
                .map(|(_, g)| g)
                .collect::<String>()
        };
        let text = |subtype: &[u8], to_unicode: ObjectId, raw: &[u8]| -> String {
            read(subtype, to_unicode, named(97, &["CP", "CQ", "AE"]), raw)
        };
        let mut filled = vec!["g0"; 97];
        filled.extend(["g61", "g62", "g63"]);

        assert_eq!(read(b"Type3", whole, named(0, &filled), b"cab"), "zxy");
        assert_eq!(text(b"Type3", made_from_names, b"cab"), "cab");
        assert_eq!(text(b"Type3", whole, b"cab"), "zxy");
        assert_eq!(text(b"Type1", made_from_names, b"ab"), "\u{FFFD}\u{FFFD}");
    }

    #[test]
    fn a_font_that_names_its_glyphs_itself_reads_tex_ligatures() {
        let doc = Document::with_version("1.5");
        let text = |codes: &[i64], raw: &[u8]| -> String {
            let mut differences = Vec::new();
            for &code in codes {
                differences.push(Object::Integer(code));
                differences.push(Object::Name(format!("G{code}X").into_bytes()));
            }
            let mut encoding = lopdf::Dictionary::new();
            encoding.set("BaseEncoding", Object::Name(b"WinAnsiEncoding".to_vec()));
            encoding.set("Differences", differences);
            let mut dict = lopdf::Dictionary::new();
            dict.set("Subtype", Object::Name(b"Type3".to_vec()));
            dict.set("Encoding", Object::Dictionary(encoding));
            build_font(&doc, &dict)
                .glyphs(raw)
                .into_iter()
                .map(|(_, g)| g)
                .collect()
        };

        assert_eq!(text(&[0x0C, 0x61, 0x6C, 0x6E], b"\x0Cnal"), "final");
        assert_eq!(text(&[0x1C, 0x61, 0x6C, 0x6E], b"\x1Cnal"), "final");
    }

    #[test]
    fn the_arcs_and_arrows_of_a_picture_font_are_no_letters() {
        let doc = Document::with_version("1.5");
        let text = |base_font: &[u8]| -> String {
            let mut dict = lopdf::Dictionary::new();
            dict.set("Subtype", Object::Name(b"Type1".to_vec()));
            dict.set("BaseFont", Object::Name(base_font.to_vec()));
            let glyphs = build_font(&doc, &dict).glyphs(b"\x04t?");
            glyphs.into_iter().map(|(_, glyph)| glyph).collect()
        };

        assert_eq!(text(b"ABCDEF+LCIRCLE10"), "");
        assert_eq!(text(b"ABCDEF+LINE10"), "");
        assert_eq!(text(b"ABCDEF+XYATIP-Medium"), "");
        assert_eq!(text(b"ABCDEF+CMR10"), "\u{FFFD}t?");
    }

    #[test]
    fn the_low_codes_of_a_tex_symbol_font_are_its_operators() {
        let doc = Document::with_version("1.5");
        let text = |base_font: &[u8], raw: &[u8]| -> String {
            let mut dict = lopdf::Dictionary::new();
            dict.set("Subtype", Object::Name(b"Type1".to_vec()));
            dict.set("BaseFont", Object::Name(base_font.to_vec()));
            build_font(&doc, &dict)
                .glyphs(raw)
                .into_iter()
                .map(|(_, g)| g)
                .collect()
        };

        assert_eq!(
            text(b"QAXFXI+txsy", b"\x00\x02\x0A\x14"),
            "\u{2212}\u{D7}\u{2297}\u{2264}"
        );
        assert_eq!(text(b"ABCDEF+CMSY10", b"\x06"), "\u{B1}");
        assert_eq!(text(b"ABCDEF+CMR10", b"\x00"), "\u{FFFD}");
    }

    #[derive(Default)]
    struct Type1<'a> {
        name: &'a str,
        program: &'a str,
        differences: &'a [(i64, &'a str)],
        map: &'a str,
    }

    impl Type1<'_> {
        fn read(&self, codes: &[u8]) -> String {
            let glyphs = self.font().glyphs(codes);
            glyphs.into_iter().map(|(_, glyph)| glyph).collect()
        }

        fn font(&self) -> Font {
            use lopdf::{Stream, dictionary};
            let mut doc = Document::new();
            let mut font = dictionary! { "Subtype" => "Type1", "BaseFont" => self.name };
            if !self.program.is_empty() {
                let program = Stream::new(dictionary! {}, self.program.into());
                let program = doc.add_object(program);
                font.set("FontDescriptor", dictionary! { "FontFile" => program });
            }
            if !self.differences.is_empty() {
                let named = |&(code, name): &(i64, &str)| {
                    [Object::Integer(code), Object::Name(name.into())]
                };
                let differences: Vec<Object> = self.differences.iter().flat_map(named).collect();
                font.set("Encoding", dictionary! { "Differences" => differences });
            }
            if !self.map.is_empty() {
                let map = Stream::new(dictionary! {}, self.map.into());
                font.set("ToUnicode", doc.add_object(map));
            }
            build_font(&doc, &font)
        }
    }

    #[test]
    fn a_font_of_signs_typed_with_letters_draws_its_signs() {
        let read = |name, glyph| {
            Type1 {
                name,
                differences: &[(0x35, glyph)],
                ..Default::default()
            }
            .read(b"5")
        };
        assert_eq!(read("ABCDEF+MathematicalPiLTStd-1", "five"), "=");
        assert_eq!(read("ABCDEF+MathematicalPiLTStd-1", "uni2212"), "\u{2212}");
        assert_eq!(read("ABCDEF+MathematicalPiLTStd-1", "H11001"), "+");
        assert_eq!(read("ABCDEF+TimesLTPro-Roman", "five"), "5");
    }

    #[test]
    fn the_names_of_a_math_font_correct_its_map() {
        let read = |name| {
            Type1 {
                name,
                differences: &[
                    (0x0F, "epsilon1"),
                    (0x21, "arrowright"),
                    (0x22, "epsilon"),
                    (0x78, "x"),
                ],
                map: "4 beginbfchar <0F> <03B5> <21> <0021> <22> <03F5> <78> <D835DC65> endbfchar",
                ..Default::default()
            }
            .read(b"\x0F\x21\x22\x78")
        };
        assert_eq!(read("ABCDEF+CMMI10"), "\u{3F5}\u{2192}\u{3B5}\u{1D465}");
        assert_eq!(read("ABCDEF+CMR10"), "\u{3B5}!\u{3F5}\u{1D465}");
        let read = |name, code: u8, glyph, mapped| {
            Type1 {
                name,
                differences: &[(code.into(), glyph)],
                map: &format!("1 beginbfchar <{code:02X}> <{mapped}> endbfchar"),
                ..Default::default()
            }
            .read(&[code])
        };
        assert_eq!(read("ABCDEF+CMMI10", 0x0F, "epsilon", "03B5"), "\u{3F5}");
        assert_eq!(read("ABCDEF+CMMI10", 0x22, "epsilon1", "03F5"), "\u{3B5}");
        assert_eq!(read("ABCDEF+CMMI10", 0x1E, "phi", "03C6"), "\u{3D5}");
        for (name, code, glyph, mapped, right) in [
            ("ABCDEF+rtxbmi", 0x1E, "phi", "03D5", "\u{3D5}"),
            ("ABCDEF+EURB10", 0x1E, "phi", "03D5", "\u{3D5}"),
            ("ABCDEF+Symbol", 0x66, "phi", "03D5", "\u{3D5}"),
            ("ABCDEF+LinLibertineI", 0x66, "phi", "03D5", "\u{3C6}"),
            ("ABCDEF+CMSY10", 0x7D, "diamond", "2662", "\u{2662}"),
            ("ABCDEF+CMSY10", 0x7E, "heart", "2661", "\u{2661}"),
            ("ABCDEF+CMSY10", 0x71, "coproduct", "2A3F", "\u{2A3F}"),
            ("ABCDEF+MSAM10", 0x06, "diamond", "25CA", "\u{25CA}"),
        ] {
            assert_eq!(read(name, code, glyph, mapped), right, "{name} {glyph}");
        }
    }

    #[test]
    fn every_extension_font_tells_the_shapes_of_its_tall_signs() {
        for (name, glyph) in [
            ("ABCDEF+CMEX10", "parenlefttp"),
            ("ABCDEF+EUEX10", "integraltext"),
            ("ABCDEF+yhcmex", "parenlefttp"),
            ("ABCDEF+txbexs", "bracketlefttp"),
            ("ABCDEF+txexs", "parenlefttpA"),
        ] {
            let font = Type1 {
                name,
                differences: &[(1, glyph)],
                ..Default::default()
            }
            .font();
            let shapes = font.tall.as_ref();
            assert!(shapes.is_some_and(|shapes| shapes[1].is_some()), "{name}");
        }
        let newtx = Type1 {
            name: "ABCDEF+txexs",
            differences: &[(0xA9, "parenlefttpA"), (0xAA, "parenrightexA")],
            ..Default::default()
        };
        assert_eq!(newtx.read(b"\xA9\xAA"), "\u{239B}\u{239F}");
    }

    #[test]
    fn a_name_that_tells_no_sign_is_no_letter_in_a_math_font() {
        let read = |name| {
            Type1 {
                name,
                program: "/Encoding 256 array dup 65 /arrowright put dup 66 /ZZ7 put def",
                ..Default::default()
            }
            .read(b"AB")
        };
        assert_eq!(read("ABCDEF+MSAM10"), "\u{2192}\u{FFFD}");
        assert_eq!(read("ABCDEF+Times"), "\u{2192}B");
    }

    #[test]
    fn names_shared_by_two_forms_of_a_letter_read_as_their_font_draws_them() {
        let read = |name, glyph| {
            Type1 {
                name,
                differences: &[(1, glyph)],
                ..Default::default()
            }
            .read(b"\x01")
        };
        assert_eq!(read("ABCDEF+MSBM10", "kappa"), "\u{3F0}");
        assert_eq!(read("ABCDEF+CMMI10", "kappa"), "\u{3BA}");
        assert_eq!(read("ABCDEF+txsym", "kappa"), "\u{3F0}");
        assert_eq!(read("ABCDEF+MSBM10", "followsorequal"), "\u{2AB8}");
        assert_eq!(read("ABCDEF+txsym", "precedesorequal"), "\u{2AB7}");
        assert_eq!(read("ABCDEF+MSAM10", "followsorequal"), "\u{227F}");
        assert_eq!(read("ABCDEF+MSAM10", "star"), "\u{2605}");
        assert_eq!(read("ABCDEF+MSAM10", "muchless"), "\u{22D8}");
        assert_eq!(read("ABCDEF+txsym", "muchgreater"), "\u{22D9}");
        assert_eq!(read("ABCDEF+CMMI10", "star"), "\u{22C6}");
        assert_eq!(read("ABCDEF+CMMI10", "phi"), "\u{3D5}");
        assert_eq!(read("ABCDEF+Times", "phi"), "\u{3C6}");
        assert_eq!(read("ABCDEF+CMSY10", "Acal"), "\u{1D49C}");
    }

    #[test]
    fn the_numbered_sizes_of_a_bracket_read_as_the_bracket() {
        assert_eq!(glyph_name_to_char("parenleftbig5"), Some('('));
        assert_eq!(glyph_name_to_char("bracerightbig7"), Some('}'));
        assert_eq!(glyph_name_to_char("parenleft5"), None);
    }

    #[test]
    fn the_signs_of_mathematics_fonts_are_known_by_their_names() {
        for (name, sign) in [
            ("bracehtipupright", '\u{23DF}'),
            ("arrowaxisright", '\u{21E2}'),
            ("nequal", '\u{2260}'),
            ("Box", '\u{25A1}'),
            ("bigsqcap", '\u{2A05}'),
            ("dblcontintegdisplay", '\u{222F}'),
            ("summationdisplay.1", '\u{2211}'),
            ("producttext2", '\u{220F}'),
            ("notlessdblequal", '\u{2270}'),
            ("notsubsetordbleql", '\u{2288}'),
            ("angleleftbig3", '\u{27E8}'),
            ("precedesorsimilar", '\u{227E}'),
        ] {
            assert_eq!(glyph_name_to_char(name), Some(sign), "{name}");
        }
        assert_eq!(math_glyph("bbR"), Some('\u{211D}'));
        assert_eq!(math_glyph("Rbbb"), Some('\u{211D}'));
    }

    #[test]
    fn no_sign_of_mathematics_is_named_twice() {
        let mut names: Vec<&str> = include_str!("../data/mathglyphs.txt")
            .lines()
            .filter(|line| !line.starts_with('#'))
            .map(|line| line.split_once(';').expect("a line without a sign").0)
            .collect();
        for name in &names {
            assert!(glyph_name_to_char(name).is_some(), "{name}");
        }
        let count = names.len();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), count);
    }

    #[test]
    fn the_private_codes_of_adobe_end_with_the_pieces_of_tall_signs() {
        assert_eq!(adobe_private('\u{F8E6}'), Some('\u{23D0}'));
        assert_eq!(adobe_private('\u{F8FE}'), Some('\u{23AD}'));
        for other in ['\u{F8E5}', '\u{F8FF}', '\u{F900}', '\u{F909}'] {
            assert_eq!(adobe_private(other), None, "{other:?}");
        }
    }

    #[test]
    fn fonts_of_mathematics_are_known_by_their_names() {
        for name in [
            "cmmi10",
            "lmmathitalic10-regular",
            "newtxmi",
            "ntxsy",
            "eusm10",
            "esint10",
            "mtmi",
        ] {
            assert!(is_math_font_name(name), "{name}");
        }
        for name in [
            "cmr10",
            "lmroman10-regular",
            "timesnewromanpsmt",
            "minionpro",
            "mtextra",
        ] {
            assert!(!is_math_font_name(name), "{name}");
        }
    }

    #[test]
    fn letters_drawn_by_a_math_alphabet_font_are_its_unicode_letters() {
        let mut encoding = Box::new([None; 256]);
        encoding[b'R' as usize] = Some('R');
        encoding[b'x' as usize] = Some('x');
        let font = |alphabet| Font {
            kind: FontKind::Simple {
                encoding: encoding.clone(),
                widths: FxHashMap::default(),
                default_width: 1000.0,
                declared_encoding: false,
            },
            to_unicode: None,
            style: FontStyle::default(),
            dingbats: false,
            alphabet,
            symbols: None,
            em_scale: 1.0,
            tall: None,
        };
        let text =
            |font: &Font| -> String { font.glyphs(b"Rx").into_iter().map(|(_, g)| g).collect() };
        assert_eq!(
            text(&font(Some(oximd_core::MathAlphabet::DoubleStruck))),
            "\u{211D}x"
        );
        assert_eq!(text(&font(None)), "Rx");

        let mut dict = lopdf::Dictionary::new();
        dict.set("BaseFont", Object::Name(b"ABCDEF+MSBM10".to_vec()));
        assert_eq!(
            math_alphabet_of(&Document::new(), &dict),
            Some(oximd_core::MathAlphabet::DoubleStruck)
        );
        dict.set("BaseFont", Object::Name(b"ABCDEF+CMMI10".to_vec()));
        assert_eq!(math_alphabet_of(&Document::new(), &dict), None);
    }

    #[test]
    fn font_weight_comes_from_the_style_name() {
        for heavy in [
            "nimbusromno9l-medi",
            "futura-heavy",
            "segoeblack",
            "lato-semibold",
            "itcavantgarde-demi",
            "roboto-mediumitalic",
            "times-bold",
            "cmbx12",
            "cmb10",
            "cmbxti10",
            "cmssbx10",
            "cmmib10",
            "cmbsy10",
            "rntxbmi7",
            "txbsys",
            "pxbmi",
            "eurb10",
            "sfbx1200",
            "ecsx1000",
        ] {
            assert!(is_heavy_weight_name(heavy), "{heavy}");
        }
        for regular in [
            "nimbusromno9l-regu",
            "futura-book",
            "opensans-light",
            "mediaevalsans-regular",
            "minionpro-regular",
            "cmr12",
            "cmbright",
            "rntxmi",
            "eurm10",
            "cmsy10",
            "cmss10",
            "sfrm1000",
            "sfpro-text",
        ] {
            assert!(!is_heavy_weight_name(regular), "{regular}");
        }
    }

    #[test]
    fn cmap_bfrange_list_form() {
        let src = b"beginbfrange <01> <02> [<0041> <0042>] endbfrange";
        let cmap = parse_cmap(src);
        assert_eq!(cmap.lookup(0x01).as_deref(), Some("A"));
        assert_eq!(cmap.lookup(0x02).as_deref(), Some("B"));
    }
}
