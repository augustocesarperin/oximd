use super::*;

pub(super) type GlyphLookup = fn(&str) -> Option<char>;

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
            if let Ok(base) = ed.get(b"BaseEncoding")
                && let Object::Name(name) = resolve(doc, base)
            {
                *encoding = named_encoding(doc, name);
            }
            let type3 = dict
                .get(b"Subtype")
                .ok()
                .and_then(|subtype| subtype.as_name().ok())
                .is_some_and(|subtype| subtype == b"Type3");
            apply_differences(ed, encoding, type3, by_name)
        }
        _ => None,
    }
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
    doc: &Document,
    dict: &lopdf::Dictionary,
    by_name: GlyphLookup,
) -> Option<[Option<char>; 256]> {
    let descriptor = font_descriptor(doc, dict)?;
    let program = |key: &[u8]| match resolve(doc, descriptor.get(key).ok()?) {
        Object::Stream(stream) => Some(stream),
        _ => None,
    };
    if let Some(program) = program(b"FontFile") {
        return type1_builtin_encoding(
            &crate::stream::decoded_stream_bytes_up_to(program, MAX_TYPE1_CLEARTEXT_BYTES),
            by_name,
        );
    }
    let program = program(b"FontFile3")?;
    let compact =
        matches!(program.dict.get(b"Subtype"), Ok(Object::Name(kind)) if kind == b"Type1C");
    compact
        .then(|| compact_builtin_encoding(&crate::stream::decoded_stream_bytes(program), by_name))
        .flatten()
}

fn compact_builtin_encoding(program: &[u8], by_name: GlyphLookup) -> Option<[Option<char>; 256]> {
    let font = ttf_parser::cff::Table::parse(program)?;
    let encoding = std::array::from_fn(|code| {
        let glyph = font
            .glyph_index(u8::try_from(code).ok()?)
            .filter(|glyph| glyph.0 != 0)?;
        by_name(font.glyph_name(glyph)?)
    });
    encoding.iter().any(Option::is_some).then_some(encoding)
}

fn type1_builtin_encoding(program: &[u8], by_name: GlyphLookup) -> Option<[Option<char>; 256]> {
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
                encoding[code] = by_name(name);
            }
        }
    }
    encoding.iter().any(Option::is_some).then_some(encoding)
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
    enc_dict: &lopdf::Dictionary,
    encoding: &mut [Option<char>; 256],
    may_name_its_own_glyphs: bool,
    by_name: GlyphLookup,
) -> Option<Vec<u32>> {
    let diffs = enc_dict
        .get(b"Differences")
        .ok()
        .and_then(|o| o.as_array().ok())?;
    let mut named = Vec::new();
    let mut code = 0usize;
    for item in diffs {
        match item {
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

pub(super) fn is_tex_symbol_font(dict: &lopdf::Dictionary) -> bool {
    font_name(dict).is_some_and(|name| {
        ["cmsy", "cmbsy", "txsy", "pxsy", "lmsy"]
            .iter()
            .any(|family| name.starts_with(family))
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
        .or_else(|| tex_glyph_list().get(name).copied())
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

pub(super) const TEX_EXTENSION_SYMBOLS: [(&str, char); 31] = [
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

pub(super) fn tex_extension_glyph(name: &str) -> Option<char> {
    let symbol = TEX_EXTENSION_SIZES
        .iter()
        .find_map(|size| name.strip_suffix(size))?;
    TEX_EXTENSION_SYMBOLS
        .iter()
        .find(|(base, _)| *base == symbol)
        .map(|&(_, ch)| ch)
}

const TEX_GLYPHS: [(&str, char); 83] = [
    ("barex", '|'),
    ("bardblex", '‖'),
    ("equalx", '='),
    ("arrowhookleft", '\u{21AA}'),
    ("arrowhookright", '\u{21A9}'),
    ("prime", '\u{2032}'),
    ("suppress", '\u{0337}'),
    ("negationslash", '\u{0338}'),
    ("mapstochar", '\u{21A6}'),
    ("mapsto", '\u{21A6}'),
    ("epsilon1", '\u{03F5}'),
    ("rho1", '\u{03F1}'),
    ("pi1", '\u{03D6}'),
    ("lscript", '\u{2113}'),
    ("dotlessj", '\u{0237}'),
    ("star", '\u{22C6}'),
    ("angbracketleft", '\u{27E8}'),
    ("angbracketright", '\u{27E9}'),
    ("llbracket", '\u{27E6}'),
    ("rrbracket", '\u{27E7}'),
    ("floorleft", '\u{230A}'),
    ("floorright", '\u{230B}'),
    ("ceilingleft", '\u{2308}'),
    ("ceilingright", '\u{2309}'),
    ("bardbl", '\u{2016}'),
    ("vextendsingle", '|'),
    ("vextenddouble", '‖'),
    ("lessmuch", '\u{226A}'),
    ("greatermuch", '\u{226B}'),
    ("similarequal", '\u{2243}'),
    ("equivasymptotic", '\u{224D}'),
    ("precedesequal", '\u{2AAF}'),
    ("followsequal", '\u{2AB0}'),
    ("follows", '\u{227B}'),
    ("precedesorcurly", '\u{227C}'),
    ("lessorequalslant", '\u{2A7D}'),
    ("greaterorequalslant", '\u{2A7E}'),
    ("lessorsimilar", '\u{2272}'),
    ("greaterorsimilar", '\u{2273}'),
    ("subsetnoteql", '\u{228A}'),
    ("subsetsqequal", '\u{2291}'),
    ("supersetsqequal", '\u{2292}'),
    ("unionsq", '\u{2294}'),
    ("intersectionsq", '\u{2293}'),
    ("unionmulti", '\u{228E}'),
    ("coproduct", '\u{2210}'),
    ("wreathproduct", '\u{2240}'),
    ("owner", '\u{220B}'),
    ("notexistential", '\u{2204}'),
    ("latticetop", '\u{22A4}'),
    ("top", '\u{22A4}'),
    ("bot", '\u{22A5}'),
    ("turnstileleft", '\u{22A2}'),
    ("turnstileright", '\u{22A3}'),
    ("defines", '\u{225C}'),
    ("diamondmath", '\u{22C4}'),
    ("circleminus", '\u{2296}'),
    ("circledivide", '\u{2298}'),
    ("circledot", '\u{2299}'),
    ("circlecopyrt", '\u{25EF}'),
    ("triangle", '\u{25B3}'),
    ("triangleinv", '\u{25BD}'),
    ("triangleleft", '\u{25C1}'),
    ("triangleright", '\u{25B7}'),
    ("square", '\u{25A1}'),
    ("squaresolid", '\u{25A0}'),
    ("diamondsolid", '\u{25C6}'),
    ("trianglesolid", '\u{25B2}'),
    ("arrownortheast", '\u{2197}'),
    ("arrowsoutheast", '\u{2198}'),
    ("arrownorthwest", '\u{2196}'),
    ("arrowsouthwest", '\u{2199}'),
    ("arrowbothv", '\u{2195}'),
    ("arrowdblbothv", '\u{21D5}'),
    ("harpoonleftup", '\u{21BC}'),
    ("harpoonleftdown", '\u{21BD}'),
    ("harpoonrightup", '\u{21C0}'),
    ("harpoonrightdown", '\u{21C1}'),
    ("Rfractur", '\u{211C}'),
    ("Ifractur", '\u{2111}'),
    ("flat", '\u{266D}'),
    ("natural", '\u{266E}'),
    ("sharp", '\u{266F}'),
];

const MT_EXTRA_GLYPHS: [(&str, char); 8] = [
    ("dotnosp", '\u{2D9}'),
    ("circumflexnosp", '\u{2C6}'),
    ("circumflexnosp2char", '\u{2C6}'),
    ("circumflexnosp3char", '\u{2C6}'),
    ("tildenosp", '\u{2DC}'),
    ("vertellipsis", '\u{22EE}'),
    ("midhorizellipsis", '\u{22EF}'),
    ("downslopeellipsis", '\u{22F1}'),
];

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

fn tex_glyph(name: &str) -> Option<char> {
    TEX_GLYPHS
        .iter()
        .chain(&MT_EXTRA_GLYPHS)
        .find(|(tex, _)| *tex == name)
        .map(|&(_, ch)| ch)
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

fn tex_glyph_list() -> &'static FxHashMap<&'static str, char> {
    static LIST: OnceLock<FxHashMap<&'static str, char>> = OnceLock::new();
    LIST.get_or_init(|| glyph_list(include_str!("../../data/texglyphlist.txt")))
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
    standard_glyph(&words)
        .or_else(|| tex_glyph(&words))
        .or_else(|| tex_glyph_list().get(words.as_str()).copied())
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
