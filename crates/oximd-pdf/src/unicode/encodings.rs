use super::*;

pub(super) type GlyphLookup = fn(&str) -> Option<char>;
pub(super) type GlyphNames = [Option<String>; 256];

pub(super) fn apply_encoding(
    doc: &Document,
    dict: &lopdf::Dictionary,
    encoding: &mut [Option<char>; 256],
    by_name: GlyphLookup,
) -> Option<Vec<u32>> {
    match resolve(doc, dict.get(b"Encoding").ok()?) {
        Object::Name(name) => {
            *encoding = named_encoding(doc, name);
            None
        }
        Object::Dictionary(ed) => {
            if let Some(name) = name_at(doc, ed, b"BaseEncoding") {
                *encoding = named_encoding(doc, name);
            }
            let type3 = name_at(doc, dict, b"Subtype") == Some(b"Type3");
            apply_differences(doc, ed, encoding, type3, by_name)
        }
        _ => None,
    }
}

pub(super) fn math_glyph_names(doc: &Document, dict: &lopdf::Dictionary, font: &str) -> GlyphNames {
    if let Some(names) = mathabx::glyph_names(font) {
        return names.map(|name| name.map(str::to_string));
    }
    let mut names = builtin_glyph_names(doc, dict).unwrap_or([const { None }; 256]);
    let differences =
        dict_at(doc, dict, b"Encoding").and_then(|own| array_at(doc, own, b"Differences"));
    let mut code = 0usize;
    for item in differences.into_iter().flatten() {
        match resolve(doc, item) {
            Object::Integer(n) => code = (*n).max(0) as usize,
            Object::Name(name) => {
                if let Some(slot) = names.get_mut(code) {
                    *slot = Some(String::from_utf8_lossy(name).into_owned());
                }
                code += 1;
            }
            _ => {}
        }
    }
    for name in names.iter_mut().flatten() {
        if let Some(tex_name) = math_time::tex_name(font, name) {
            *name = tex_name.to_string();
        }
    }
    names
}

pub(super) fn declares_base_encoding(doc: &Document, dict: &lopdf::Dictionary) -> bool {
    match dict.get(b"Encoding").map(|encoding| resolve(doc, encoding)) {
        Ok(Object::Name(_)) => true,
        Ok(Object::Dictionary(encoding)) => encoding.has(b"BaseEncoding"),
        _ => false,
    }
}

// ISO 32000-1 9.6.6.1: without a base encoding, a Type 1 font starts from the built-in
// encoding of its font program.
pub(super) fn builtin_encoding(
    names: &GlyphNames,
    by_name: GlyphLookup,
) -> Option<[Option<char>; 256]> {
    let encoding = std::array::from_fn(|code| by_name(names[code].as_deref()?));
    encoding.iter().any(Option::is_some).then_some(encoding)
}

pub(super) fn builtin_glyph_names(doc: &Document, dict: &lopdf::Dictionary) -> Option<GlyphNames> {
    let descriptor = font_descriptor(doc, dict)?;
    let program = |key: &[u8]| match resolve(doc, descriptor.get(key).ok()?) {
        Object::Stream(stream) => Some(stream),
        _ => None,
    };
    if let Some(program) = program(b"FontFile") {
        return type1_glyph_names(
            &decode_stream_up_to(doc, program, MAX_TYPE1_CLEARTEXT_BYTES).bytes,
        );
    }
    let program = program(b"FontFile3")?;
    (name_at(doc, &program.dict, b"Subtype") == Some(b"Type1C"))
        .then(|| compact_glyph_names(&decode_stream(doc, program).bytes))
        .flatten()
}

fn compact_glyph_names(program: &[u8]) -> Option<GlyphNames> {
    let font = ttf_parser::cff::Table::parse(program)?;
    Some(std::array::from_fn(|code| {
        let glyph = font
            .glyph_index(u8::try_from(code).ok()?)
            .filter(|glyph| glyph.0 != 0)?;
        font.glyph_name(glyph).map(str::to_string)
    }))
}

fn type1_glyph_names(program: &[u8]) -> Option<GlyphNames> {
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
    let mut names = [const { None }; 256];
    for entry in tokens.windows(4) {
        if let ["dup", code, name, "put"] = entry {
            let code = code.parse::<usize>().ok().filter(|&code| code < 256);
            if let (Some(code), Some(name)) = (code, name.strip_prefix('/')) {
                names[code] = Some(name.to_string());
            }
        }
    }
    Some(names)
}

pub(super) fn named_encoding(doc: &Document, name: &[u8]) -> [Option<char>; 256] {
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

/// A Type 3 font may name its glyphs as it likes. When most of its names read as no character, the
/// names are its own and none of them is read: its codes keep the base encoding, as the fonts that
/// TeX output is drawn in keep the codes of their letters, and the codes it gives a name of their own
/// are given back. A name given to many codes only fills the codes the font does not draw. A code
/// named `.notdef` draws no glyph and reads as none, but where the base encoding puts the space:
/// there it spaces the words, as MuPDF reads it.
pub(super) fn apply_differences(
    doc: &Document,
    enc_dict: &lopdf::Dictionary,
    encoding: &mut [Option<char>; 256],
    may_name_its_own_glyphs: bool,
    by_name: GlyphLookup,
) -> Option<Vec<u32>> {
    let diffs = array_at(doc, enc_dict, b"Differences")?;
    let mut named = Vec::new();
    let mut code = 0usize;
    for item in diffs {
        match resolve(doc, item) {
            Object::Integer(n) => code = (*n).max(0) as usize,
            Object::Name(name) => {
                if code < 256 {
                    let glyph = by_name(&String::from_utf8_lossy(name));
                    named.push((code, name.as_slice(), glyph));
                }
                code += 1;
            }
            _ => {}
        }
    }
    let notdef = |name: &[u8]| name == b".notdef";
    let unread = named
        .iter()
        .filter(|(_, name, glyph)| glyph.is_none() && !notdef(name))
        .count();
    let its_own = may_name_its_own_glyphs && unread * 2 > named.len();
    for &(code, name, glyph) in &named {
        if notdef(name) && encoding[code] == Some(' ') {
            continue;
        }
        if !its_own || notdef(name) {
            encoding[code] = glyph;
        }
    }
    let mut uses: FxHashMap<&[u8], usize> = FxHashMap::default();
    for &(_, name, _) in &named {
        *uses.entry(name).or_default() += 1;
    }
    its_own.then(|| {
        named
            .iter()
            .filter(|(_, name, _)| uses[name] == 1)
            .map(|&(code, ..)| code as u32)
            .collect()
    })
}

// TeX math symbols encoding (OMS, as in cmsy10), codes 0-31
pub(super) const TEX_SYMBOL_LOW_CODES: [char; 32] = [
    '\u{2212}', '\u{22C5}', '\u{D7}', '\u{2217}', '\u{F7}', '\u{22C4}', '\u{B1}', '\u{2213}',
    '\u{2295}', '\u{2296}', '\u{2297}', '\u{2298}', '\u{2299}', '\u{25EF}', '\u{2218}', '\u{2219}',
    '\u{224D}', '\u{2261}', '\u{2286}', '\u{2287}', '\u{2264}', '\u{2265}', '\u{2AAF}', '\u{2AB0}',
    '\u{223C}', '\u{2248}', '\u{2282}', '\u{2283}', '\u{226A}', '\u{226B}', '\u{227A}', '\u{227B}',
];

pub(super) fn is_tex_symbol_font(doc: &Document, dict: &lopdf::Dictionary) -> bool {
    const FAMILIES: [&str; 7] = [
        "cmsy",
        "cmbsy",
        "lmsy",
        "lmbsy",
        "lmmathsymbols",
        "txsy",
        "pxsy",
    ];
    font_name(doc, dict).is_some_and(|name| {
        FAMILIES.iter().any(|family| name.starts_with(family))
            && MathAlphabet::of_font(&name) == Some(MathAlphabet::Script)
    })
}

pub(super) const MAX_TYPE1_CLEARTEXT_BYTES: usize = 256 << 10;

pub(super) fn control_whitespace(code: usize) -> Option<char> {
    matches!(code, 0x09 | 0x0A | 0x0D).then_some(' ')
}

pub(super) fn winansi_char(code: usize) -> Option<char> {
    static TABLE: OnceLock<[Option<char>; 256]> = OnceLock::new();
    TABLE.get_or_init(winansi_base).get(code).copied().flatten()
}

pub(super) fn winansi_base() -> [Option<char>; 256] {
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

pub(super) fn math_glyph(name: &str) -> Option<char> {
    match name {
        "phi" => Some('\u{03D5}'),
        "phi1" => Some('\u{03C6}'),
        "heart" => Some('\u{2661}'),
        "diamond" => Some('\u{2662}'),
        "coproduct" => Some('\u{2A3F}'),
        _ => match name.as_bytes() {
            [letter @ b'A'..=b'Z', b'c', b'a', b'l'] => {
                Some(MathAlphabet::Script.letter(char::from(*letter)))
            }
            [b'b', b'b', letter] | [letter @ b'A'..=b'Z', b'b', b'b', b'b']
                if letter.is_ascii_alphabetic() =>
            {
                Some(MathAlphabet::DoubleStruck.letter(char::from(*letter)))
            }
            _ => glyph_name_to_char(name),
        },
    }
}

pub(super) fn msam_glyph(name: &str) -> Option<char> {
    match name {
        "diamond" => Some('\u{25CA}'),
        "star" => Some('\u{2605}'),
        "muchless" => Some('\u{22D8}'),
        "muchgreater" => Some('\u{22D9}'),
        _ => math_glyph(name),
    }
}

pub(super) fn msbm_glyph(name: &str) -> Option<char> {
    match name {
        "kappa" => Some('\u{03F0}'),
        "precedesorequal" => Some('\u{2AB7}'),
        "followsorequal" => Some('\u{2AB8}'),
        _ => msam_glyph(name),
    }
}

const TEX_LUNATE_EPSILON: usize = 0x0F;
const TEX_EPSILON: usize = 0x22;

pub(super) fn drawn_sign(code: usize, name: &str, by_name: GlyphLookup) -> Option<char> {
    match code {
        TEX_LUNATE_EPSILON if name.starts_with("epsilon") => Some('\u{03F5}'),
        TEX_EPSILON if name.starts_with("epsilon") => Some('\u{03B5}'),
        _ => by_name(name),
    }
}

pub(super) fn glyph_name_to_char(name: &str) -> Option<char> {
    if name == ".notdef" || name.is_empty() {
        return None;
    }
    if let Some(digits) = name.strip_prefix("uni").and_then(|rest| rest.get(..4))
        && let Ok(cp) = u32::from_str_radix(digits, 16)
    {
        return char::from_u32(cp);
    }
    if let Some(rest) = name.strip_prefix('u')
        && (4..=6).contains(&rest.len())
        && rest.bytes().all(|b| b.is_ascii_hexdigit())
        && let Ok(cp) = u32::from_str_radix(rest, 16)
    {
        return char::from_u32(cp);
    }
    if let Some(dot) = name.find('.')
        && dot > 0
    {
        return glyph_name_to_char(&name[..dot]);
    }
    if let Some(ch) = tex_extension_glyph(name)
        .or_else(|| standard_glyph(name))
        .or_else(|| tex_glyph(name))
        .or_else(|| piece_of_a_tall_sign(name))
        .or_else(|| small_capital_or_old_figure(name))
        .or_else(|| named_in_words(name))
        .or_else(|| mathematical_pi(name))
        .or_else(|| callout_number(name))
    {
        return Some(ch);
    }
    let mut chars = name.chars();
    if let (Some(c), None) = (chars.next(), chars.next()) {
        return Some(c);
    }
    None
}

pub(super) const TEX_EXTENSION_SIZES: [&str; 9] = [
    "display", "text", "Bigg", "bigg", "Big", "big", "widest", "wider", "wide",
];

pub(super) const TEX_EXTENSION_SYMBOLS: [(&str, char); 55] = [
    ("parenleft", '('),
    ("parenright", ')'),
    ("bracketleft", '['),
    ("bracketright", ']'),
    ("braceleft", '{'),
    ("braceright", '}'),
    ("angbracketleft", '⟨'),
    ("angbracketright", '⟩'),
    ("angleleft", '⟨'),
    ("angleright", '⟩'),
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
    ("intersectionsq", '\u{2A05}'),
    ("cupdot", '\u{2A03}'),
    ("iinteg", '\u{222C}'),
    ("iiinteg", '\u{222D}'),
    ("iiiinteg", '\u{2A0C}'),
    ("dblcontinteg", '\u{222F}'),
    ("tplcontinteg", '\u{2230}'),
    ("clckwcontinteg", '\u{2232}'),
    ("cntrclckwcontinteg", '\u{2233}'),
    ("varclckwcontinteg", '\u{2232}'),
    ("varcntrclckwcontinteg", '\u{2233}'),
    ("squarecontinteg", '\u{2A16}'),
    ("contdblintegral", '\u{222F}'),
    ("conttripleintegral", '\u{2230}'),
    ("clockwiseintegral", '\u{2231}'),
    ("clockwisecontintegral", '\u{2232}'),
    ("anticlockwisecontintegral", '\u{2233}'),
    ("fIntegral", '\u{2A0F}'),
    ("dblbracketleft", '\u{27E6}'),
    ("dblbracketright", '\u{27E7}'),
    ("lbag", '\u{27C5}'),
    ("rbag", '\u{27C6}'),
    ("hat", '^'),
    ("tilde", '~'),
];

pub(super) fn tex_extension_glyph(name: &str) -> Option<char> {
    let name = name.trim_end_matches(|step: char| step.is_ascii_digit());
    let symbol = TEX_EXTENSION_SIZES
        .iter()
        .find_map(|size| name.strip_suffix(size))?;
    TEX_EXTENSION_SYMBOLS
        .iter()
        .find(|(base, _)| *base == symbol)
        .map(|&(_, ch)| ch)
}

const LATEX_SYMBOLS: [(&str, char); 11] = [
    ("a1", '\u{22B2}'),
    ("a2", '\u{22B4}'),
    ("a3", '\u{22B3}'),
    ("a4", '\u{22B5}'),
    ("a48", '\u{2127}'),
    ("a49", '\u{22C8}'),
    ("a50", '\u{25A1}'),
    ("a51", '\u{25C7}'),
    ("a59", '\u{21DD}'),
    ("a60", '\u{228F}'),
    ("a61", '\u{2290}'),
];

pub(super) fn latex_symbol(name: &str) -> Option<char> {
    LATEX_SYMBOLS
        .iter()
        .find(|(code, _)| *code == name)
        .map(|&(_, ch)| ch)
        .or_else(|| glyph_name_to_char(name))
}

fn mathematical_pi(name: &str) -> Option<char> {
    const CAPITALS: &str = "ΑΒΓΔΕΖΗΘΙΚΛΜΝΞΟΠΡΣΤΥΦΧΨΩ";
    const SMALL_LETTERS: &str = "αβγδεζηθικλμνξοπρσςτυφχψω";
    let number: usize = name.strip_prefix('H')?.parse().ok()?;
    let letter = |alphabet: &str, first: usize| alphabet.chars().nth(number.checked_sub(first)?);
    match number {
        11001 => Some('+'),
        11002 => Some('\u{2212}'),
        11005 => Some('='),
        11009 => Some('∞'),
        11021 => Some('<'),
        11022 => Some('>'),
        11032 | 11541 => Some('\u{2032}'),
        11350 => Some('≥'),
        20841 => Some('|'),
        _ => letter(CAPITALS, 9001).or_else(|| letter(SMALL_LETTERS, 9251)),
    }
}

const PIECES_OF_TALL_SIGNS: [(&str, char); 25] = [
    ("arrowvertex", '\u{23D0}'),
    ("arrowhorizex", '\u{23AF}'),
    ("registersans", '®'),
    ("copyrightsans", '©'),
    ("trademarksans", '™'),
    ("parenlefttp", '⎛'),
    ("parenleftex", '⎜'),
    ("parenleftbt", '⎝'),
    ("bracketlefttp", '⎡'),
    ("bracketleftex", '⎢'),
    ("bracketleftbt", '⎣'),
    ("bracelefttp", '⎧'),
    ("braceleftmid", '⎨'),
    ("braceleftbt", '⎩'),
    ("braceex", '⎪'),
    ("integralex", '⎮'),
    ("parenrighttp", '⎞'),
    ("parenrightex", '⎟'),
    ("parenrightbt", '⎠'),
    ("bracketrighttp", '⎤'),
    ("bracketrightex", '⎥'),
    ("bracketrightbt", '⎦'),
    ("bracerighttp", '⎫'),
    ("bracerightmid", '⎬'),
    ("bracerightbt", '⎭'),
];

fn piece_of_a_tall_sign(name: &str) -> Option<char> {
    let name = name_of_the_piece(name);
    PIECES_OF_TALL_SIGNS
        .iter()
        .find(|(piece, _)| *piece == name)
        .map(|&(_, ch)| ch)
}

fn small_capital_or_old_figure(name: &str) -> Option<char> {
    match name.strip_suffix("small") {
        Some(capital) => standard_glyph(capital)?.to_lowercase().next(),
        None => standard_glyph(name.strip_suffix("oldstyle")?),
    }
}

/// The character that a code Adobe gave out in the private area stands for: a small capital or an
/// old-style figure lies 0xF700 above its character, and the pieces of tall signs follow 0xF8E6.
pub(super) fn adobe_private(ch: char) -> Option<char> {
    let code = u32::from(ch);
    match code {
        0xF721
        | 0xF724
        | 0xF726
        | 0xF730..=0xF739
        | 0xF73F
        | 0xF760..=0xF77A
        | 0xF7A1
        | 0xF7A2
        | 0xF7A8
        | 0xF7AF
        | 0xF7B4
        | 0xF7B8
        | 0xF7BF
        | 0xF7E0..=0xF7FF => char::from_u32(code - 0xF700),
        _ => {
            let piece = usize::try_from(code.checked_sub(0xF8E6)?).ok()?;
            PIECES_OF_TALL_SIGNS.get(piece).map(|&(_, ch)| ch)
        }
    }
}

pub(super) fn standard_glyph(name: &str) -> Option<char> {
    if name == "sfthyphen" {
        return Some('-');
    }
    adobe_glyph_list().get(name).copied()
}

fn tex_glyph(name: &str) -> Option<char> {
    static LIST: OnceLock<FxHashMap<&'static str, char>> = OnceLock::new();
    LIST.get_or_init(|| {
        let mut list = glyph_list(include_str!("../../data/texglyphlist.txt"));
        list.extend(glyph_list(include_str!("../../data/mathglyphs.txt")));
        list
    })
    .get(name)
    .copied()
}

pub(super) fn adobe_glyph_list() -> &'static FxHashMap<&'static str, char> {
    static LIST: OnceLock<FxHashMap<&'static str, char>> = OnceLock::new();
    LIST.get_or_init(|| glyph_list(include_str!("../../data/glyphlist.txt")))
}

fn glyph_list(source: &'static str) -> FxHashMap<&'static str, char> {
    source
        .lines()
        .filter(|line| !line.starts_with('#'))
        .filter_map(|line| {
            let (name, codes) = line.split_once(';')?;
            let first = codes.split(',').next()?;
            let code = u32::from_str_radix(first, 16).ok()?;
            Some((name, char::from_u32(code)?))
        })
        .collect()
}

/// The names the Mathematica fonts give their glyphs, in words that open with capitals: a number
/// after the name for a larger size, `Cap` or `Script` before a letter, `L` or `R` before a
/// bracket, a way before `Arrow`, and otherwise the words of an Adobe name, as `Equal` for `equal`.
fn named_in_words(name: &str) -> Option<char> {
    if !name.starts_with(|ch: char| ch.is_ascii_uppercase()) {
        return None;
    }
    let name = name.trim_end_matches(|ch: char| ch.is_ascii_digit());
    if name.len() < 3 {
        return None;
    }
    if let Some(letter) = name.strip_prefix("Cap") {
        return standard_glyph(letter).filter(|ch| ch.is_uppercase());
    }
    if let Some(letter) = name.strip_prefix("Script") {
        let mut chars = letter.chars();
        return match (chars.next(), chars.next()) {
            (Some(ch), None) if ch.is_ascii_alphabetic() => {
                Some(oximd_core::MathAlphabet::Script.letter(ch))
            }
            _ => None,
        };
    }
    let brackets = |name: &str| {
        BRACKETS_IN_WORDS
            .iter()
            .find(|(word, ..)| *word == name)
            .map(|&(_, left, right)| (left, right))
    };
    if let Some((left, _)) = name.strip_prefix('L').and_then(brackets) {
        return Some(left);
    }
    if let Some((_, right)) = name.strip_prefix('R').and_then(brackets) {
        return Some(right);
    }
    if let Some(way) = name.strip_suffix("Arrow") {
        let adobe = match way {
            "LeftRight" => "arrowboth".to_string(),
            "UpDown" => "arrowupdn".to_string(),
            _ => format!("arrow{}", way.to_ascii_lowercase()),
        };
        return standard_glyph(&adobe);
    }
    if let Some(&(_, ch)) = SHAPES_IN_WORDS.iter().find(|(word, _)| *word == name) {
        return Some(ch);
    }
    let words = name.to_ascii_lowercase();
    standard_glyph(&words).or_else(|| tex_glyph(&words))
}

const BRACKETS_IN_WORDS: [(&str, char, char); 7] = [
    ("Paren", '(', ')'),
    ("Bracket", '[', ']'),
    ("Brace", '{', '}'),
    ("AngleBracket", '\u{27E8}', '\u{27E9}'),
    ("DoubleBracket", '\u{27E6}', '\u{27E7}'),
    ("Floor", '\u{230A}', '\u{230B}'),
    ("Ceiling", '\u{2308}', '\u{2309}'),
];

const SHAPES_IN_WORDS: [(&str, char); 6] = [
    ("SolidCircle", '\u{25CF}'),
    ("EmptyCircle", '\u{25CB}'),
    ("SolidSquare", '\u{25A0}'),
    ("EmptySquare", '\u{25A1}'),
    ("SolidDiamond", '\u{25C6}'),
    ("EmptyDiamond", '\u{25C7}'),
];

/// The numbers that mark the lines of a listing, as the fonts of callouts name them: a number word
/// and `inv` for a white numeral on a black disc, `circle` and a number for one in a ring.
fn callout_number(name: &str) -> Option<char> {
    const WORDS: [&str; 10] = [
        "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    ];
    if let Some(word) = name.strip_suffix("inv") {
        let at = WORDS.iter().position(|number| *number == word)?;
        return char::from_u32(0x2776 + at as u32);
    }
    let number: u32 = name.strip_prefix("circle")?.parse().ok()?;
    (1..=20)
        .contains(&number)
        .then(|| char::from_u32(0x2460 + number - 1))
        .flatten()
}
