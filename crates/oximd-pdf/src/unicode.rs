use std::collections::HashMap;
use std::sync::OnceLock;

use lopdf::{Document, Object, ObjectId};

use crate::standard_fonts::{StandardMetrics, standard_metrics};
use crate::symbol_fonts::SymbolFont;

const FALLBACK_WIDTH: f64 = 500.0;

pub struct FontMaps {
    fonts: HashMap<String, Font>,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct FontStyle {
    pub bold: bool,
    pub italic: bool,
    pub monospace: bool,
    pub math: bool,
}

struct Font {
    kind: FontKind,
    to_unicode: Option<CMap>,
    style: FontStyle,
    dingbats: bool,
    alphabet: Option<oximd_core::MathAlphabet>,
    symbols: Option<SymbolFont>,
}

const FIRST_PRINTABLE_CODE: u32 = 0x20;

enum FontKind {
    Simple {
        encoding: Box<[Option<char>; 256]>,
        widths: HashMap<u32, f64>,
        default_width: f64,
        declared_encoding: bool,
    },
    Composite {
        widths: HashMap<u32, f64>,
        default_width: f64,
        bytes_per_code: usize,
    },
}

impl FontMaps {
    pub fn from_page(doc: &Document, page_id: ObjectId) -> FontMaps {
        Self::from_font_dict(doc, page_font_dict(doc, page_id))
    }

    pub(crate) fn from_resources(doc: &Document, resources: &lopdf::Dictionary) -> FontMaps {
        let font_dict = resources
            .get(b"Font")
            .ok()
            .and_then(|o| resolve_dict(doc, o));
        Self::from_font_dict(doc, font_dict)
    }

    fn from_font_dict(doc: &Document, font_dict: Option<&lopdf::Dictionary>) -> FontMaps {
        let fonts = font_dict
            .into_iter()
            .flat_map(|dict| dict.iter())
            .filter_map(|(name, value)| {
                let font = build_font(doc, resolve_dict(doc, value)?);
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

    pub fn style(&self, font: &str) -> FontStyle {
        self.fonts.get(font).map(|f| f.style).unwrap_or_default()
    }

    pub(crate) fn glyphs(&self, font: &str, raw: &[u8]) -> Vec<(u32, String)> {
        match self.fonts.get(font) {
            Some(f) => f.glyphs(raw),
            None => fallback_glyphs(raw),
        }
    }

    pub(crate) fn draws_symbols(&self, font: &str) -> bool {
        self.fonts
            .get(font)
            .is_some_and(|font| font.symbols.is_some())
    }

    pub(crate) fn applies_word_spacing(&self, font: &str) -> bool {
        !matches!(self.fonts.get(font).map(|font| &font.kind),
            Some(FontKind::Composite { bytes_per_code, .. }) if *bytes_per_code != 1)
    }
}

impl Font {
    fn width(&self, code: u32) -> f64 {
        match &self.kind {
            FontKind::Simple {
                widths,
                default_width,
                ..
            } => widths.get(&code).copied().unwrap_or(*default_width),
            FontKind::Composite {
                widths,
                default_width,
                ..
            } => widths.get(&code).copied().unwrap_or(*default_width),
        }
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
            FontKind::Composite { bytes_per_code, .. } => raw
                .chunks((*bytes_per_code).max(1))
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
        if let Some(text) = self.to_unicode.as_ref().and_then(|map| map.lookup(code)) {
            return match self
                .symbols
                .and_then(|font| font.char_for_mapped_text(&text))
            {
                Some(Some(drawn)) => drawn.to_string(),
                Some(None) if self.dingbats => '\u{2022}'.to_string(),
                _ => expand_ligatures(text),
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
            Some(ch) => expand_ligatures(ch.to_string()),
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

fn math_alphabet_of(dict: &lopdf::Dictionary) -> Option<oximd_core::MathAlphabet> {
    let name = dict.get(b"BaseFont").ok()?.as_name().ok()?;
    let name = String::from_utf8_lossy(name).to_ascii_lowercase();
    oximd_core::MathAlphabet::of_font(name.rsplit('+').next().unwrap_or(&name))
}

fn is_dingbat_font(dict: &lopdf::Dictionary) -> bool {
    let Some(name) = dict.get(b"BaseFont").ok().and_then(|o| o.as_name().ok()) else {
        return false;
    };
    let name = String::from_utf8_lossy(name).to_ascii_lowercase();
    let bare = name.rsplit('+').next().unwrap_or(&name);
    ["wingding", "webding", "dingbat"]
        .iter()
        .any(|family| bare.contains(family))
}

fn expand_ligatures(glyph: String) -> String {
    if !glyph.contains(|ch| ('\u{FB00}'..='\u{FB06}').contains(&ch)) {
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
            _ => expanded.push(ch),
        }
    }
    expanded
}

#[cfg(test)]
pub(crate) fn resolve_show_string(fonts: &FontMaps, font: &str, raw: &[u8]) -> String {
    fonts
        .glyphs(font, raw)
        .into_iter()
        .map(|(_, glyph)| glyph)
        .collect()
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
    let subtype = dict
        .get(b"Subtype")
        .ok()
        .and_then(|o| o.as_name().ok())
        .map(|n| n.to_vec())
        .unwrap_or_default();

    let to_unicode = dict
        .get(b"ToUnicode")
        .ok()
        .and_then(|o| stream_bytes(doc, o))
        .map(|bytes| parse_cmap(&bytes));

    let mut font = if subtype == b"Type0" {
        build_composite(doc, dict, to_unicode)
    } else {
        build_simple(doc, dict, to_unicode)
    };
    font.dingbats = is_dingbat_font(dict);
    font.alphabet = math_alphabet_of(dict);
    font.symbols = dict
        .get(b"BaseFont")
        .ok()
        .and_then(|name| name.as_name().ok())
        .and_then(|name| SymbolFont::of_base_font(&String::from_utf8_lossy(name)));
    font
}

fn build_simple(doc: &Document, dict: &lopdf::Dictionary, to_unicode: Option<CMap>) -> Font {
    let mut encoding = Box::new([None; 256]);
    for (i, slot) in winansi_base().iter().enumerate() {
        encoding[i] = *slot;
    }
    let declared_encoding = declares_base_encoding(doc, dict);
    if !declared_encoding {
        if let Some(builtin) = builtin_encoding(doc, dict) {
            for (slot, glyph) in encoding.iter_mut().zip(builtin) {
                if glyph.is_some() {
                    *slot = glyph;
                }
            }
        }
    }
    apply_encoding(doc, dict, &mut encoding);
    if is_tex_symbol_font(dict) {
        for (slot, symbol) in encoding.iter_mut().zip(TEX_SYMBOL_LOW_CODES) {
            if slot.is_none_or(char::is_whitespace) {
                *slot = Some(symbol);
            }
        }
    }

    let (mut widths, mut default_width) = simple_widths(doc, dict);
    if let Some(scale) = type3_width_scale(doc, dict) {
        widths.values_mut().for_each(|width| *width *= scale);
        default_width *= scale;
    }
    if widths.is_empty() {
        fill_missing_simple_widths(dict, &encoding, &mut widths, &mut default_width);
    }
    let mut style = detect_style(doc, dict);
    let letter_widths: HashMap<u32, f64> = widths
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
    style.monospace |= (has_uniform_widths(&widths) || has_uniform_widths(&letter_widths))
        && standard_font_metrics(dict).is_none_or(|metrics| metrics.is_fixed_pitch())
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
    }
}

fn build_composite(doc: &Document, dict: &lopdf::Dictionary, to_unicode: Option<CMap>) -> Font {
    let bytes_per_code = 2;

    let descendant = dict
        .get(b"DescendantFonts")
        .ok()
        .and_then(|o| first_descendant(doc, o));

    let (widths, default_width, style) = match descendant {
        Some(cid) => {
            let (w, dw) = composite_widths(doc, cid);
            (w, dw, detect_style(doc, cid))
        }
        None => (HashMap::new(), 1000.0, FontStyle::default()),
    };

    Font {
        kind: FontKind::Composite {
            widths,
            default_width,
            bytes_per_code,
        },
        to_unicode,
        style,
        dingbats: false,
        alphabet: None,
        symbols: None,
    }
}

fn apply_encoding(doc: &Document, dict: &lopdf::Dictionary, encoding: &mut [Option<char>; 256]) {
    let enc = match dict.get(b"Encoding").ok() {
        Some(e) => e,
        None => return,
    };
    let enc = resolve(doc, enc);
    match enc {
        Object::Name(name) => *encoding = named_encoding(doc, name),
        Object::Dictionary(ed) => {
            if let Ok(base) = ed.get(b"BaseEncoding") {
                if let Object::Name(name) = resolve(doc, base) {
                    *encoding = named_encoding(doc, name);
                }
            }
            apply_differences(ed, encoding);
        }
        _ => {}
    }
}

fn declares_base_encoding(doc: &Document, dict: &lopdf::Dictionary) -> bool {
    match dict.get(b"Encoding").map(|encoding| resolve(doc, encoding)) {
        Ok(Object::Name(_)) => true,
        Ok(Object::Dictionary(encoding)) => encoding.has(b"BaseEncoding"),
        _ => false,
    }
}

// ISO 32000-1 9.6.6.1: without a base encoding, a Type 1 font starts from the built-in
// encoding of its font program.
fn builtin_encoding(doc: &Document, dict: &lopdf::Dictionary) -> Option<[Option<char>; 256]> {
    let program = font_descriptor(doc, dict)?.get(b"FontFile").ok()?;
    let program = match resolve(doc, program) {
        Object::Stream(stream) => {
            crate::stream::decoded_stream_bytes_up_to(stream, MAX_TYPE1_CLEARTEXT_BYTES)
        }
        _ => return None,
    };
    type1_builtin_encoding(&program)
}

pub(crate) fn type1_builtin_encoding(program: &[u8]) -> Option<[Option<char>; 256]> {
    let cleartext = program
        .windows(b"eexec".len())
        .position(|window| window == b"eexec")
        .map_or(program, |end| &program[..end]);
    let text = String::from_utf8_lossy(cleartext).replace('/', " /");
    let (_, declaration) = text.split_once(" /Encoding")?;
    let tokens: Vec<&str> = declaration
        .split_ascii_whitespace()
        .take_while(|token| *token != "def")
        .collect();
    let mut encoding = [None; 256];
    for entry in tokens.windows(4) {
        if let ["dup", code, name, "put"] = entry {
            let code = code.parse::<usize>().ok().filter(|&code| code < 256);
            if let (Some(code), Some(name)) = (code, name.strip_prefix('/')) {
                encoding[code] = glyph_name_to_char(name);
            }
        }
    }
    encoding.iter().any(Option::is_some).then_some(encoding)
}

fn named_encoding(doc: &Document, name: &[u8]) -> [Option<char>; 256] {
    let mut font = lopdf::Dictionary::new();
    font.set("Type", "Font");
    font.set("Encoding", Object::Name(name.to_vec()));
    match font.get_font_encoding(doc) {
        Ok(lopdf::Encoding::OneByteEncoding(table)) => std::array::from_fn(|i| {
            table[i]
                .and_then(|glyph| char::from_u32(u32::from(glyph.utf16_code_unit())))
                .or_else(|| control_whitespace(i))
        }),
        _ => [None; 256],
    }
}

pub(crate) fn decode_pdf_text_string(doc: &Document, bytes: &[u8]) -> String {
    if let Some(bytes) = bytes.strip_prefix(&[0xfe, 0xff]) {
        return utf16be_string(bytes);
    }
    if let Some(bytes) = bytes.strip_prefix(&[0xef, 0xbb, 0xbf]) {
        return String::from_utf8_lossy(bytes).into_owned();
    }
    let encoding = named_encoding(doc, b"PDFDocEncoding");
    bytes
        .iter()
        .map(|&b| encoding[b as usize].unwrap_or('\u{fffd}'))
        .collect()
}

fn apply_differences(enc_dict: &lopdf::Dictionary, encoding: &mut [Option<char>; 256]) {
    let diffs = match enc_dict
        .get(b"Differences")
        .ok()
        .and_then(|o| o.as_array().ok())
    {
        Some(a) => a,
        None => return,
    };
    let mut code = 0usize;
    for item in diffs {
        match item {
            Object::Integer(n) => code = (*n).max(0) as usize,
            Object::Name(name) => {
                if code < 256 {
                    encoding[code] = glyph_name_to_char(&String::from_utf8_lossy(name));
                }
                code += 1;
            }
            _ => {}
        }
    }
}

fn simple_widths(doc: &Document, dict: &lopdf::Dictionary) -> (HashMap<u32, f64>, f64) {
    let mut widths = HashMap::new();
    let first = dict
        .get(b"FirstChar")
        .ok()
        .and_then(as_i64)
        .unwrap_or(0)
        .max(0) as u32;
    if let Some(arr) = dict.get(b"Widths").ok().and_then(|o| resolve_array(doc, o)) {
        for (i, w) in arr.iter().enumerate() {
            let Some(code) = u32::try_from(i).ok().and_then(|i| first.checked_add(i)) else {
                break;
            };
            if let Some(v) = as_f64(w) {
                widths.insert(code, v);
            }
        }
    }
    let default = font_descriptor(doc, dict)
        .and_then(|fd| fd.get(b"MissingWidth").ok().and_then(as_f64))
        .unwrap_or(0.0);
    (widths, default)
}

fn type3_width_scale(doc: &Document, dict: &lopdf::Dictionary) -> Option<f64> {
    let is_type3 = dict
        .get(b"Subtype")
        .ok()
        .and_then(|o| o.as_name().ok())
        .is_some_and(|name| name == b"Type3");
    if !is_type3 {
        return None;
    }
    let matrix = dict
        .get(b"FontMatrix")
        .ok()
        .and_then(|o| resolve_array(doc, o))?;
    let scale = matrix.first().and_then(as_f64)?.abs() * 1000.0;
    (scale.is_finite() && scale > 0.0).then_some(scale)
}

fn standard_font_metrics(dict: &lopdf::Dictionary) -> Option<&'static StandardMetrics> {
    dict.get(b"BaseFont")
        .ok()
        .and_then(|o| o.as_name().ok())
        .and_then(|name| standard_metrics(&String::from_utf8_lossy(name)))
}

fn fill_missing_simple_widths(
    dict: &lopdf::Dictionary,
    encoding: &[Option<char>; 256],
    widths: &mut HashMap<u32, f64>,
    default_width: &mut f64,
) {
    let metrics = standard_font_metrics(dict);
    if let Some(metrics) = metrics {
        for (code, ch) in encoding.iter().enumerate() {
            if let Some(width) = ch.and_then(|ch| metrics.width(ch)) {
                widths.insert(code as u32, width);
            }
        }
    }
    if *default_width <= 0.0 {
        *default_width = metrics.map_or(FALLBACK_WIDTH, |m| m.average);
    }
}

fn composite_widths(doc: &Document, cid: &lopdf::Dictionary) -> (HashMap<u32, f64>, f64) {
    let mut widths = HashMap::new();
    let default = cid.get(b"DW").ok().and_then(as_f64).unwrap_or(1000.0);
    if let Some(w) = cid.get(b"W").ok().and_then(|o| resolve_array(doc, o)) {
        let mut i = 0;
        while i < w.len() {
            let start = match as_i64(&w[i]) {
                Some(v) => v.max(0) as u32,
                None => {
                    i += 1;
                    continue;
                }
            };
            if i + 1 >= w.len() {
                break;
            }
            match &w[i + 1] {
                Object::Array(list) => {
                    for (j, item) in list.iter().enumerate() {
                        let Some(code) = u32::try_from(j).ok().and_then(|j| start.checked_add(j))
                        else {
                            break;
                        };
                        if let Some(v) = as_f64(item) {
                            widths.insert(code, v);
                        }
                    }
                    i += 2;
                }
                _ => {
                    if i + 2 >= w.len() {
                        break;
                    }
                    let end = as_i64(&w[i + 1]).unwrap_or(start as i64).max(0) as u32;
                    let val = as_f64(&w[i + 2]).unwrap_or(default);
                    if end >= start && end - start <= 65_535 {
                        for c in start..=end {
                            widths.insert(c, val);
                        }
                    }
                    i += 3;
                }
            }
        }
    }
    (widths, default)
}

// FontDescriptor /Flags bits, ISO 32000-1 table 121
const FLAG_FIXED_PITCH: u32 = 1 << 0;
const FLAG_ITALIC: u32 = 1 << 6;
const FLAG_FORCE_BOLD: u32 = 1 << 18;
const BOLD_FONT_WEIGHT: i64 = 600;

fn is_heavy_weight_name(bare: &str) -> bool {
    let style = bare.rsplit_once(['-', ',']).map_or("", |(_, style)| style);
    ["bold", "black", "heavy", "demi"]
        .iter()
        .any(|weight| bare.contains(weight))
        || style.starts_with("medi")
        || is_tex_bold_name(bare)
}

fn is_tex_bold_name(bare: &str) -> bool {
    let family = bare.trim_end_matches(|ch: char| ch.is_ascii_digit());
    let bold_series = ["bx", "bi", "bl", "sx"];
    ["cm", "ec", "sf"].iter().any(|prefix| {
        family.strip_prefix(prefix).is_some_and(|series| {
            bold_series.iter().any(|code| series.starts_with(code))
                || series == "b"
                || series.starts_with("ssbx")
                || series.starts_with("ssdc")
        })
    }) || matches!(family, "cmmib" | "cmbsy")
}

const MIN_GLYPHS_FOR_PITCH_CHECK: usize = 12;

fn declares_wider_glyphs(
    doc: &Document,
    dict: &lopdf::Dictionary,
    widths: &HashMap<u32, f64>,
) -> bool {
    let Some(pitch) = widths.values().copied().find(|&width| width > 0.0) else {
        return false;
    };
    font_descriptor(doc, dict)
        .and_then(|descriptor| descriptor.get(b"MaxWidth").ok())
        .and_then(as_f64)
        .is_some_and(|max| max >= pitch * WIDE_GLYPH_RATIO)
}

const WIDE_GLYPH_RATIO: f64 = 1.8;

fn has_uniform_widths(widths: &HashMap<u32, f64>) -> bool {
    let mut drawn = widths.values().copied().filter(|&width| width > 0.0);
    let Some(first) = drawn.next() else {
        return false;
    };
    let (mut narrowest, mut widest, mut count) = (first, first, 1);
    for width in drawn {
        narrowest = narrowest.min(width);
        widest = widest.max(width);
        count += 1;
    }
    count >= MIN_GLYPHS_FOR_PITCH_CHECK && widest - narrowest <= widest * 0.01
}

fn detect_style(doc: &Document, dict: &lopdf::Dictionary) -> FontStyle {
    let mut style = FontStyle::default();

    if let Some(name) = dict.get(b"BaseFont").ok().and_then(|o| o.as_name().ok()) {
        let name = String::from_utf8_lossy(name);
        let bare = name
            .rsplit('+')
            .next()
            .unwrap_or(&name)
            .to_ascii_lowercase();
        if is_heavy_weight_name(&bare) {
            style.bold = true;
        }
        if bare.contains("italic") || bare.contains("oblique") {
            style.italic = true;
        }
        if is_monospace_font_name(&bare) {
            style.monospace = true;
        }
        style.math = is_math_font_name(&bare);
    }

    if let Some(fd) = font_descriptor(doc, dict) {
        if let Some(flags) = fd.get(b"Flags").ok().and_then(as_i64) {
            let flags = flags as u32;
            style.monospace |= flags & FLAG_FIXED_PITCH != 0;
            style.italic |= flags & FLAG_ITALIC != 0;
            style.bold |= flags & FLAG_FORCE_BOLD != 0;
        }
        if let Some(weight) = fd.get(b"FontWeight").ok().and_then(as_i64) {
            style.bold |= weight >= BOLD_FONT_WEIGHT;
        }
    }

    style
}

// TeX math symbols encoding (OMS, as in cmsy10), codes 0-31
const TEX_SYMBOL_LOW_CODES: [char; 32] = [
    '\u{2212}', '\u{22C5}', '\u{D7}', '\u{2217}', '\u{F7}', '\u{22C4}', '\u{B1}', '\u{2213}',
    '\u{2295}', '\u{2296}', '\u{2297}', '\u{2298}', '\u{2299}', '\u{25EF}', '\u{2218}', '\u{2219}',
    '\u{224D}', '\u{2261}', '\u{2286}', '\u{2287}', '\u{2264}', '\u{2265}', '\u{2AAF}', '\u{2AB0}',
    '\u{223C}', '\u{2248}', '\u{2282}', '\u{2283}', '\u{226A}', '\u{226B}', '\u{227A}', '\u{227B}',
];

fn is_tex_symbol_font(dict: &lopdf::Dictionary) -> bool {
    let Some(name) = dict.get(b"BaseFont").ok().and_then(|o| o.as_name().ok()) else {
        return false;
    };
    let name = String::from_utf8_lossy(name).to_ascii_lowercase();
    let bare = name.rsplit('+').next().unwrap_or(&name);
    ["cmsy", "cmbsy", "txsy", "pxsy", "lmsy"]
        .iter()
        .any(|family| bare.starts_with(family))
}

fn is_math_font_name(bare: &str) -> bool {
    const MATH_FAMILIES: [&str; 12] = [
        "cmmi", "cmsy", "cmex", "cmbsy", "msam", "msbm", "eufm", "eurm", "rsfs", "txmi", "txsy",
        "pxmi",
    ];
    MATH_FAMILIES.iter().any(|family| bare.starts_with(family)) || bare.contains("math")
}

fn font_descriptor<'a>(
    doc: &'a Document,
    dict: &'a lopdf::Dictionary,
) -> Option<&'a lopdf::Dictionary> {
    dict.get(b"FontDescriptor")
        .ok()
        .and_then(|o| resolve_dict(doc, o))
}

fn first_descendant<'a>(doc: &'a Document, obj: &'a Object) -> Option<&'a lopdf::Dictionary> {
    let arr = resolve_array(doc, obj)?;
    resolve_dict(doc, arr.first()?)
}

pub(crate) fn page_resources(doc: &Document, page_id: ObjectId) -> Option<&lopdf::Dictionary> {
    let mut current = doc.get_dictionary(page_id).ok()?;
    for _ in 0..32 {
        if let Some(resources) = current
            .get(b"Resources")
            .ok()
            .and_then(|o| resolve_dict(doc, o))
        {
            return Some(resources);
        }
        current = resolve_dict(doc, current.get(b"Parent").ok()?)?;
    }
    None
}

fn page_font_dict(doc: &Document, page_id: ObjectId) -> Option<&lopdf::Dictionary> {
    let mut current = doc.get_dictionary(page_id).ok()?;
    for _ in 0..32 {
        if let Some(res) = current
            .get(b"Resources")
            .ok()
            .and_then(|o| resolve_dict(doc, o))
        {
            if let Some(fonts) = res.get(b"Font").ok().and_then(|o| resolve_dict(doc, o)) {
                return Some(fonts);
            }
        }
        match current.get(b"Parent").ok() {
            Some(parent) => match resolve_dict(doc, parent) {
                Some(p) => current = p,
                None => break,
            },
            None => break,
        }
    }
    None
}

fn resolve<'a>(doc: &'a Document, obj: &'a Object) -> &'a Object {
    match obj {
        Object::Reference(id) => doc.get_object(*id).unwrap_or(obj),
        _ => obj,
    }
}

pub(crate) fn resolve_dict<'a>(
    doc: &'a Document,
    obj: &'a Object,
) -> Option<&'a lopdf::Dictionary> {
    match obj {
        Object::Dictionary(d) => Some(d),
        Object::Reference(id) => doc.get_object(*id).ok().and_then(|o| o.as_dict().ok()),
        _ => None,
    }
}

fn resolve_array<'a>(doc: &'a Document, obj: &'a Object) -> Option<&'a Vec<Object>> {
    match obj {
        Object::Array(a) => Some(a),
        Object::Reference(id) => doc.get_object(*id).ok().and_then(|o| o.as_array().ok()),
        _ => None,
    }
}

fn stream_bytes(doc: &Document, obj: &Object) -> Option<Vec<u8>> {
    let obj = match obj {
        Object::Reference(id) => doc.get_object(*id).ok()?,
        other => other,
    };
    obj.as_stream()
        .ok()
        .map(|stream| crate::stream::decoded_stream_bytes_up_to(stream, MAX_CMAP_BYTES))
}

fn as_i64(obj: &Object) -> Option<i64> {
    match obj {
        Object::Integer(v) => Some(*v),
        Object::Real(v) => Some(*v as i64),
        _ => None,
    }
}

fn as_f64(obj: &Object) -> Option<f64> {
    match obj {
        Object::Integer(v) => Some(*v as f64),
        Object::Real(v) => Some(*v),
        _ => None,
    }
}

struct CMap {
    single: HashMap<u32, (usize, String)>,
    ranges: Vec<CmapRange>,
}

struct CmapRange {
    order: usize,
    lo: u32,
    hi: u32,
    dst: RangeDst,
}

enum RangeDst {
    Base(Vec<u16>),
    List(Vec<String>),
}

impl CMap {
    fn lookup(&self, code: u32) -> Option<String> {
        let single = self.single.get(&code);
        let range = self
            .ranges
            .iter()
            .rev()
            .find(|range| (range.lo..=range.hi).contains(&code));
        match (single, range) {
            (Some((order, text)), range) if range.is_none_or(|range| range.order < *order) => {
                Some(text.clone())
            }
            (_, Some(range)) => range.text(code),
            _ => None,
        }
    }
}

impl CmapRange {
    fn text(&self, code: u32) -> Option<String> {
        let offset = code - self.lo;
        match &self.dst {
            RangeDst::Base(units) => {
                let mut units = units.clone();
                if let Some(last) = units.last_mut() {
                    *last = last.wrapping_add(offset as u16);
                }
                Some(String::from_utf16_lossy(&units))
            }
            RangeDst::List(list) => list.get(offset as usize).cloned(),
        }
    }
}

const MAX_CMAP_BYTES: usize = 8 << 20;
const MAX_TYPE1_CLEARTEXT_BYTES: usize = 256 << 10;

#[derive(Debug, PartialEq)]
enum Tok<'a> {
    Hex(Vec<u8>),
    ArrStart,
    ArrEnd,
    Word(&'a [u8]),
}

fn tokenize_cmap(bytes: &[u8]) -> Vec<Tok<'_>> {
    let mut toks = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        let c = bytes[i];
        match c {
            b'%' => {
                while i < bytes.len() && bytes[i] != b'\n' && bytes[i] != b'\r' {
                    i += 1;
                }
            }
            b'<' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'<' {
                    toks.push(Tok::Word(b"<<"));
                    i += 2;
                } else {
                    let mut hex = Vec::new();
                    i += 1;
                    while i < bytes.len() && bytes[i] != b'>' {
                        let h = bytes[i];
                        if h.is_ascii_hexdigit() {
                            hex.push(h);
                        }
                        i += 1;
                    }
                    i += 1;
                    toks.push(Tok::Hex(hex_to_bytes(&hex)));
                }
            }
            b'>' => {
                if i + 1 < bytes.len() && bytes[i + 1] == b'>' {
                    toks.push(Tok::Word(b">>"));
                    i += 2;
                } else {
                    i += 1;
                }
            }
            b'[' => {
                toks.push(Tok::ArrStart);
                i += 1;
            }
            b']' => {
                toks.push(Tok::ArrEnd);
                i += 1;
            }
            b')' => i += 1,
            b'(' => {
                let mut depth = 1;
                i += 1;
                while i < bytes.len() && depth > 0 {
                    match bytes[i] {
                        b'\\' => i += 1,
                        b'(' => depth += 1,
                        b')' => depth -= 1,
                        _ => {}
                    }
                    i += 1;
                }
            }
            b'/' => {
                i += 1;
                while i < bytes.len() && !is_delim_or_ws(bytes[i]) {
                    i += 1;
                }
            }
            _ if c.is_ascii_whitespace() => i += 1,
            _ => {
                let start = i;
                while i < bytes.len() && !is_delim_or_ws(bytes[i]) {
                    i += 1;
                }
                toks.push(Tok::Word(&bytes[start..i]));
            }
        }
    }
    toks
}

fn is_delim_or_ws(b: u8) -> bool {
    b.is_ascii_whitespace() || matches!(b, b'<' | b'>' | b'[' | b']' | b'(' | b')' | b'/' | b'%')
}

fn parse_cmap(bytes: &[u8]) -> CMap {
    let toks = tokenize_cmap(bytes);
    let mut single = HashMap::new();
    let mut ranges = Vec::new();
    let mut order = 0usize;
    let mut i = 0;
    while i < toks.len() {
        match &toks[i] {
            Tok::Word(b"beginbfchar") => {
                i += 1;
                while i < toks.len() && toks[i] != Tok::Word(b"endbfchar") {
                    if let (Some(Tok::Hex(src)), Some(Tok::Hex(dst))) =
                        (toks.get(i), toks.get(i + 1))
                    {
                        order += 1;
                        single.insert(be_u32(src), (order, utf16be_string(dst)));
                        i += 2;
                    } else {
                        i += 1;
                    }
                }
            }
            Tok::Word(b"beginbfrange") => {
                i += 1;
                while i < toks.len() && toks[i] != Tok::Word(b"endbfrange") {
                    let lo = match toks.get(i) {
                        Some(Tok::Hex(h)) => be_u32(h),
                        _ => {
                            i += 1;
                            continue;
                        }
                    };
                    let hi = match toks.get(i + 1) {
                        Some(Tok::Hex(h)) => be_u32(h),
                        _ => {
                            i += 1;
                            continue;
                        }
                    };
                    match toks.get(i + 2) {
                        Some(Tok::Hex(dst)) => {
                            order += 1;
                            ranges.push(CmapRange {
                                order,
                                lo,
                                hi,
                                dst: RangeDst::Base(utf16be_units(dst)),
                            });
                            i += 3;
                        }
                        Some(Tok::ArrStart) => {
                            let mut list = Vec::new();
                            let mut j = i + 3;
                            while j < toks.len() && toks[j] != Tok::ArrEnd {
                                if let Tok::Hex(h) = &toks[j] {
                                    list.push(utf16be_string(h));
                                }
                                j += 1;
                            }
                            order += 1;
                            ranges.push(CmapRange {
                                order,
                                lo,
                                hi,
                                dst: RangeDst::List(list),
                            });
                            i = j + 1;
                        }
                        _ => i += 2,
                    }
                }
            }
            _ => i += 1,
        }
    }
    CMap { single, ranges }
}

fn hex_to_bytes(hex: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(hex.len() / 2 + 1);
    let mut i = 0;
    while i + 1 < hex.len() {
        let hi = hex_val(hex[i]);
        let lo = hex_val(hex[i + 1]);
        out.push((hi << 4) | lo);
        i += 2;
    }
    if i < hex.len() {
        out.push(hex_val(hex[i]) << 4);
    }
    out
}

fn hex_val(b: u8) -> u8 {
    match b {
        b'0'..=b'9' => b - b'0',
        b'a'..=b'f' => b - b'a' + 10,
        b'A'..=b'F' => b - b'A' + 10,
        _ => 0,
    }
}

fn be_u32(bytes: &[u8]) -> u32 {
    let mut v = 0u32;
    for &b in bytes.iter().take(4) {
        v = (v << 8) | b as u32;
    }
    v
}

fn utf16be_units(bytes: &[u8]) -> Vec<u16> {
    bytes
        .chunks(2)
        .map(|c| ((c[0] as u16) << 8) | *c.get(1).unwrap_or(&0) as u16)
        .collect()
}

fn utf16be_string(bytes: &[u8]) -> String {
    String::from_utf16_lossy(&utf16be_units(bytes))
}

fn control_whitespace(code: usize) -> Option<char> {
    matches!(code, 0x09 | 0x0A | 0x0D).then_some(' ')
}

fn winansi_char(code: usize) -> Option<char> {
    static TABLE: OnceLock<[Option<char>; 256]> = OnceLock::new();
    TABLE.get_or_init(winansi_base).get(code).copied().flatten()
}

fn winansi_base() -> [Option<char>; 256] {
    let mut t: [Option<char>; 256] = std::array::from_fn(control_whitespace);
    for b in 0x20u32..=0x7E {
        t[b as usize] = char::from_u32(b);
    }
    for b in 0xA0u32..=0xFF {
        t[b as usize] = char::from_u32(b);
    }
    const SPECIALS: &[(usize, u32)] = &[
        (0x80, 0x20AC),
        (0x82, 0x201A),
        (0x83, 0x0192),
        (0x84, 0x201E),
        (0x85, 0x2026),
        (0x86, 0x2020),
        (0x87, 0x2021),
        (0x88, 0x02C6),
        (0x89, 0x2030),
        (0x8A, 0x0160),
        (0x8B, 0x2039),
        (0x8C, 0x0152),
        (0x8E, 0x017D),
        (0x91, 0x2018),
        (0x92, 0x2019),
        (0x93, 0x201C),
        (0x94, 0x201D),
        (0x95, 0x2022),
        (0x96, 0x2013),
        (0x97, 0x2014),
        (0x98, 0x02DC),
        (0x99, 0x2122),
        (0x9A, 0x0161),
        (0x9B, 0x203A),
        (0x9C, 0x0153),
        (0x9E, 0x017E),
        (0x9F, 0x0178),
    ];
    for &(b, cp) in SPECIALS {
        t[b] = char::from_u32(cp);
    }
    t
}

fn glyph_name_to_char(name: &str) -> Option<char> {
    if name == ".notdef" || name.is_empty() {
        return None;
    }
    if let Some(digits) = name.strip_prefix("uni").and_then(|rest| rest.get(..4)) {
        if let Ok(cp) = u32::from_str_radix(digits, 16) {
            return char::from_u32(cp);
        }
    }
    if let Some(rest) = name.strip_prefix('u') {
        if (4..=6).contains(&rest.len()) && rest.bytes().all(|b| b.is_ascii_hexdigit()) {
            if let Ok(cp) = u32::from_str_radix(rest, 16) {
                return char::from_u32(cp);
            }
        }
    }
    if let Some(dot) = name.find('.') {
        if dot > 0 {
            return glyph_name_to_char(&name[..dot]);
        }
    }
    if let Some(ch) = tex_extension_glyph(name).or_else(|| standard_glyph(name)) {
        return Some(ch);
    }
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return Some(c);
    }
    None
}

const TEX_EXTENSION_SIZES: [&str; 9] = [
    "display", "text", "Bigg", "bigg", "Big", "big", "widest", "wider", "wide",
];

const TEX_EXTENSION_SYMBOLS: [(&str, char); 31] = [
    ("parenleft", '('),
    ("parenright", ')'),
    ("bracketleft", '['),
    ("bracketright", ']'),
    ("braceleft", '{'),
    ("braceright", '}'),
    ("angbracketleft", '⟨'),
    ("angbracketright", '⟩'),
    ("floorleft", '⌊'),
    ("floorright", '⌋'),
    ("ceilingleft", '⌈'),
    ("ceilingright", '⌉'),
    ("slash", '/'),
    ("backslash", '\\'),
    ("radical", '√'),
    ("summation", '∑'),
    ("product", '∏'),
    ("coproduct", '∐'),
    ("integral", '∫'),
    ("contintegral", '∮'),
    ("union", '⋃'),
    ("intersection", '⋂'),
    ("unionmulti", '⨄'),
    ("unionsq", '⨆'),
    ("logicaland", '⋀'),
    ("logicalor", '⋁'),
    ("circledot", '⨀'),
    ("circleplus", '⨁'),
    ("circlemultiply", '⨂'),
    ("hat", '^'),
    ("tilde", '~'),
];

fn tex_extension_glyph(name: &str) -> Option<char> {
    let symbol = TEX_EXTENSION_SIZES
        .iter()
        .find_map(|size| name.strip_suffix(size))?;
    TEX_EXTENSION_SYMBOLS
        .iter()
        .find(|(base, _)| *base == symbol)
        .map(|&(_, ch)| ch)
}

fn standard_glyph(name: &str) -> Option<char> {
    if name == "sfthyphen" {
        return Some('-');
    }
    adobe_glyph_list().get(name).copied()
}

fn adobe_glyph_list() -> &'static HashMap<&'static str, char> {
    static LIST: OnceLock<HashMap<&'static str, char>> = OnceLock::new();
    LIST.get_or_init(|| {
        include_str!("../data/glyphlist.txt")
            .lines()
            .filter(|line| !line.starts_with('#'))
            .filter_map(|line| {
                let (name, code) = line.split_once(';')?;
                let ch = u32::from_str_radix(code, 16)
                    .ok()
                    .and_then(char::from_u32)?;
                Some((name, ch))
            })
            .collect()
    })
}

const MONOSPACE_FAMILIES: [&str; 9] = [
    "mono",
    "courier",
    "consol",
    "typewriter",
    "menlo",
    "monaco",
    "sourcecode",
    "firacode",
    "cascadia",
];

pub fn is_monospace_font_name(name: &str) -> bool {
    let bare: String = name
        .chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|ch| ch.to_ascii_lowercase())
        .collect();
    let bare = bare.replace("monotype", "");
    MONOSPACE_FAMILIES
        .iter()
        .any(|family| bare.contains(family))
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
    fn a_stray_closing_paren_does_not_stall_the_tokenizer() {
        let src = b"beginbfchar ) <41> <0042> endbfchar";
        assert_eq!(tokenize_cmap(src).len(), 4);
        assert_eq!(parse_cmap(src).lookup(0x41).as_deref(), Some("B"));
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
    fn unnamed_dingbats_become_bullets_and_unnamed_text_stays_flagged() {
        let font = |dingbats| Font {
            kind: FontKind::Composite {
                widths: HashMap::new(),
                default_width: 1000.0,
                bytes_per_code: 2,
            },
            to_unicode: None,
            style: FontStyle::default(),
            dingbats,
            alphabet: None,
            symbols: None,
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
        assert!(is_dingbat_font(&dict));
        dict.set("BaseFont", Object::Name(b"ABCDEF+Times-Roman".to_vec()));
        assert!(!is_dingbat_font(&dict));
    }

    #[test]
    fn symbol_font_codes_mapped_to_private_use_read_as_what_the_font_draws() {
        let font = |symbols, dingbats| Font {
            kind: FontKind::Composite {
                widths: HashMap::new(),
                default_width: 1000.0,
                bytes_per_code: 2,
            },
            to_unicode: Some(parse_cmap(
                b"6 beginbfchar <0001> <F075> <0002> <F0B7> <0003> <F061> \
                  <0004> <F0FC> <0005> <F0FA> <0006> <00A7> endbfchar",
            )),
            style: FontStyle::default(),
            dingbats,
            alphabet: None,
            symbols,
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
                widths: HashMap::new(),
                default_width: 1000.0,
                declared_encoding: false,
            },
            to_unicode: None,
            style: FontStyle::default(),
            dingbats,
            alphabet: None,
            symbols,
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
                widths: HashMap::new(),
                default_width: 1000.0,
                declared_encoding,
            },
            to_unicode: None,
            style: FontStyle::default(),
            dingbats: false,
            alphabet: None,
            symbols: None,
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

    #[test]
    fn letters_drawn_by_a_math_alphabet_font_are_its_unicode_letters() {
        let mut encoding = Box::new([None; 256]);
        encoding[b'R' as usize] = Some('R');
        encoding[b'x' as usize] = Some('x');
        let font = |alphabet| Font {
            kind: FontKind::Simple {
                encoding: encoding.clone(),
                widths: HashMap::new(),
                default_width: 1000.0,
                declared_encoding: false,
            },
            to_unicode: None,
            style: FontStyle::default(),
            dingbats: false,
            alphabet,
            symbols: None,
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
            math_alphabet_of(&dict),
            Some(oximd_core::MathAlphabet::DoubleStruck)
        );
        dict.set("BaseFont", Object::Name(b"ABCDEF+CMMI10".to_vec()));
        assert_eq!(math_alphabet_of(&dict), None);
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
