use super::*;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TallShape {
    pub(crate) top: i16,
    pub(crate) bottom: i16,
    pub(crate) sign: TallSign,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum TallSign {
    Delimiter(char),
    Operator(char),
    Radical,
    Piece(char, PiecePart),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum PiecePart {
    Top,
    Middle,
    Bottom,
    Extender,
}

pub(super) const EXTENSION_NAMES: [&str; 128] = [
    "parenleftbig",
    "parenrightbig",
    "bracketleftbig",
    "bracketrightbig",
    "floorleftbig",
    "floorrightbig",
    "ceilingleftbig",
    "ceilingrightbig",
    "braceleftbig",
    "bracerightbig",
    "angbracketleftbig",
    "angbracketrightbig",
    "vextendsingle",
    "vextenddouble",
    "slashbig",
    "backslashbig",
    "parenleftBig",
    "parenrightBig",
    "parenleftbigg",
    "parenrightbigg",
    "bracketleftbigg",
    "bracketrightbigg",
    "floorleftbigg",
    "floorrightbigg",
    "ceilingleftbigg",
    "ceilingrightbigg",
    "braceleftbigg",
    "bracerightbigg",
    "angbracketleftbigg",
    "angbracketrightbigg",
    "slashbigg",
    "backslashbigg",
    "parenleftBigg",
    "parenrightBigg",
    "bracketleftBigg",
    "bracketrightBigg",
    "floorleftBigg",
    "floorrightBigg",
    "ceilingleftBigg",
    "ceilingrightBigg",
    "braceleftBigg",
    "bracerightBigg",
    "angbracketleftBigg",
    "angbracketrightBigg",
    "slashBigg",
    "backslashBigg",
    "slashBig",
    "backslashBig",
    "parenlefttp",
    "parenrighttp",
    "bracketlefttp",
    "bracketrighttp",
    "bracketleftbt",
    "bracketrightbt",
    "bracketleftex",
    "bracketrightex",
    "bracelefttp",
    "bracerighttp",
    "braceleftbt",
    "bracerightbt",
    "braceleftmid",
    "bracerightmid",
    "braceex",
    "arrowvertex",
    "parenleftbt",
    "parenrightbt",
    "parenleftex",
    "parenrightex",
    "angbracketleftBig",
    "angbracketrightBig",
    "unionsqtext",
    "unionsqdisplay",
    "contintegraltext",
    "contintegraldisplay",
    "circledottext",
    "circledotdisplay",
    "circleplustext",
    "circleplusdisplay",
    "circlemultiplytext",
    "circlemultiplydisplay",
    "summationtext",
    "producttext",
    "integraltext",
    "uniontext",
    "intersectiontext",
    "unionmultitext",
    "logicalandtext",
    "logicalortext",
    "summationdisplay",
    "productdisplay",
    "integraldisplay",
    "uniondisplay",
    "intersectiondisplay",
    "unionmultidisplay",
    "logicalanddisplay",
    "logicalordisplay",
    "coproducttext",
    "coproductdisplay",
    "hatwide",
    "hatwider",
    "hatwidest",
    "tildewide",
    "tildewider",
    "tildewidest",
    "bracketleftBig",
    "bracketrightBig",
    "floorleftBig",
    "floorrightBig",
    "ceilingleftBig",
    "ceilingrightBig",
    "braceleftBig",
    "bracerightBig",
    "radicalbig",
    "radicalBig",
    "radicalbigg",
    "radicalBigg",
    "radicalbt",
    "radicalvertex",
    "radicaltp",
    "arrowvertexdbl",
    "arrowtp",
    "arrowbt",
    "bracehtipdownleft",
    "bracehtipdownright",
    "bracehtipupleft",
    "bracehtipupright",
    "arrowdbltp",
    "arrowdblbt",
];

const SIGN_SIZES: [(&str, i16, i16); 6] = [
    ("Bigg", 40, -2960),
    ("bigg", 40, -2360),
    ("Big", 40, -1760),
    ("big", 40, -1160),
    ("display", 0, DISPLAY_DEPTH),
    ("text", 0, TEXT_DEPTH),
];

const SIZES_NAMED_FIRST: [(&str, i16, i16); 7] = [
    ("hugellbracket", 40, -2960),
    ("hugerrbracket", 40, -2960),
    ("LARGE", 40, -2360),
    ("Large", 40, -1760),
    ("large", 40, -1160),
    ("huge", 0, DISPLAY_DEPTH),
    ("big", 0, TEXT_DEPTH),
];

const ROOTS_OF_SYMBOL_FONTS: [&str; 2] = ["radical", "radicallow"];

const PIECES: [(&str, char, PiecePart, i16, i16); 29] = [
    ("parenlefttp", '(', PiecePart::Top, 40, -1770),
    ("parenleftex", '(', PiecePart::Extender, 10, -610),
    ("parenleftbt", '(', PiecePart::Bottom, 50, -1760),
    ("parenrighttp", ')', PiecePart::Top, 40, -1770),
    ("parenrightex", ')', PiecePart::Extender, 10, -610),
    ("parenrightbt", ')', PiecePart::Bottom, 50, -1760),
    ("bracketlefttp", '[', PiecePart::Top, 40, -1760),
    ("bracketleftex", '[', PiecePart::Extender, 0, -600),
    ("bracketleftbt", '[', PiecePart::Bottom, 40, -1760),
    ("bracketrighttp", ']', PiecePart::Top, 40, -1760),
    ("bracketrightex", ']', PiecePart::Extender, 0, -600),
    ("bracketrightbt", ']', PiecePart::Bottom, 40, -1760),
    ("bracelefttp", '{', PiecePart::Top, 0, -910),
    ("braceleftmid", '{', PiecePart::Middle, 10, -1810),
    ("braceleftbt", '{', PiecePart::Bottom, 10, -900),
    ("bracerighttp", '}', PiecePart::Top, 0, -910),
    ("bracerightmid", '}', PiecePart::Middle, 10, -1810),
    ("bracerightbt", '}', PiecePart::Bottom, 10, -900),
    ("braceex", '{', PiecePart::Extender, 10, -310),
    ("vextendsingle", '|', PiecePart::Extender, 0, -600),
    ("vextenddouble", '\u{2016}', PiecePart::Extender, 0, -600),
    ("barex", '|', PiecePart::Extender, 0, -600),
    ("bardblex", '\u{2016}', PiecePart::Extender, 0, -600),
    ("arrowvertex", '|', PiecePart::Extender, 0, -600),
    ("arrowvertexdbl", '\u{2016}', PiecePart::Extender, 0, -600),
    ("arrowdblvertex", '\u{2016}', PiecePart::Extender, 0, -600),
    ("radicalbt", '\u{221A}', PiecePart::Bottom, 20, -1800),
    ("radicalvertex", '\u{221A}', PiecePart::Extender, 20, -620),
    ("radicaltp", '\u{221A}', PiecePart::Top, 40, -580),
];

const PIECES_OF_NEWTX: [(&str, i16, i16); 28] = [
    ("parenlefttp", 0, -1220),
    ("parenleftex", 625, -21),
    ("parenleftbt", 0, -1220),
    ("parenrighttp", 0, -1220),
    ("parenrightex", 625, -21),
    ("parenrightbt", 0, -1220),
    ("parenlefttpA", 1444, 0),
    ("parenleftexA", 625, -21),
    ("parenleftbtA", 1444, 0),
    ("parenrighttpA", 1444, 0),
    ("parenrightexA", 625, -21),
    ("parenrightbtA", 1444, 0),
    ("bracketlefttp", 600, -22),
    ("bracketleftex", 635, -12),
    ("bracketleftbt", 620, 0),
    ("bracketrighttp", 600, -22),
    ("bracketrightex", 635, -11),
    ("bracketrightbt", 620, 0),
    ("bracelefttp", 605, -20),
    ("bracerighttp", 605, -20),
    ("braceleftbt", 620, -5),
    ("bracerightbt", 620, -5),
    ("braceex", 320, -20),
    ("arrowvertex", 620, -20),
    ("arrowvertexdbl", 625, -20),
    ("radicaltp", 56, -244),
    ("radicalvertex", 10, -290),
    ("radicalbt", 10, -2960),
];

fn piece_of_newtx(name: &str) -> Option<TallShape> {
    let &(_, top, bottom) = PIECES_OF_NEWTX.iter().find(|piece| piece.0 == name)?;
    let shape = tall_shape_of_name(name_of_the_piece(name))?;
    Some(TallShape {
        top,
        bottom,
        ..shape
    })
}

pub(super) fn name_of_the_piece(name: &str) -> &str {
    name.strip_suffix('A').unwrap_or(name)
}

pub(super) fn tall_shape_of_name(name: &str) -> Option<TallShape> {
    if ROOTS_OF_SYMBOL_FONTS.contains(&name) {
        return Some(TallShape {
            top: 40,
            bottom: -960,
            sign: TallSign::Radical,
        });
    }
    if let Some(&(_, of, part, top, bottom)) = PIECES.iter().find(|piece| piece.0 == name) {
        let sign = TallSign::Piece(of, part);
        return Some(TallShape { top, bottom, sign });
    }
    let (name, variant) = name.split_once('.').unwrap_or((name, ""));
    let (ch, top, bottom) = sized_sign(name).or_else(|| {
        let depth = if variant.ends_with("dsp") {
            DISPLAY_DEPTH
        } else {
            TEXT_DEPTH
        };
        name.starts_with("uni")
            .then(|| glyph_name_to_char(name))
            .flatten()
            .filter(|&ch| is_integral(ch))
            .map(|ch| (ch, 0, depth))
    })?;
    let bottom = match bottom {
        DISPLAY_DEPTH if is_integral(ch) => INTEGRAL_DISPLAY_DEPTH,
        TEXT_DEPTH if is_integral(ch) => INTEGRAL_TEXT_DEPTH,
        bottom => bottom,
    };
    let sign = match ch {
        '\u{221A}' => TallSign::Radical,
        '('
        | ')'
        | '['
        | ']'
        | '{'
        | '}'
        | '/'
        | '\\'
        | '\u{2308}'..='\u{230B}'
        | '\u{27C5}'
        | '\u{27C6}'
        | '\u{27E6}'..='\u{27E9}' => TallSign::Delimiter(ch),
        '^' | '~' => return None,
        _ => TallSign::Operator(ch),
    };
    Some(TallShape { top, bottom, sign })
}

fn sized_sign(name: &str) -> Option<(char, i16, i16)> {
    let sized = numbered_size(name).or_else(|| {
        SIGN_SIZES
            .iter()
            .find_map(|&(size, top, bottom)| Some((name.strip_suffix(size)?, top, bottom)))
    });
    if let Some((base, top, bottom)) = sized {
        let &(_, ch) = TEX_EXTENSION_SYMBOLS
            .iter()
            .find(|(symbol, _)| *symbol == base)?;
        return Some((ch, top, bottom));
    }
    let &(_, top, bottom) = SIZES_NAMED_FIRST
        .iter()
        .find(|(size, ..)| name.starts_with(size))?;
    Some((glyph_name_to_char(name)?, top, bottom))
}

pub(crate) fn is_integral(ch: char) -> bool {
    matches!(
        ch,
        '\u{222B}'..='\u{2233}' | '\u{2A0C}' | '\u{2A0F}' | '\u{2A16}'
    )
}

fn numbered_size(name: &str) -> Option<(&str, i16, i16)> {
    let (base, step) = name.rsplit_once("big")?;
    let step: i16 = step.parse().ok().filter(|step| (1..=19).contains(step))?;
    Some((base, 40, -860 - 300 * step))
}

pub(super) fn is_piece_of_a_tall_sign(name: &str) -> bool {
    let name = name_of_the_piece(name);
    PIECES.iter().any(|piece| piece.0 == name)
}

const TEXT_DEPTH: i16 = -1000;
const DISPLAY_DEPTH: i16 = -1400;
const INTEGRAL_TEXT_DEPTH: i16 = -1111;
const INTEGRAL_DISPLAY_DEPTH: i16 = -2222;

const EXTENSION_FAMILIES: [&str; 15] = [
    "cmex", "lmex", "txex", "txbex", "pxex", "pxbex", "rtxex", "rpxex", "ntxex", "euex", "yhcmex",
    "mtex", "mt2ex", "mt2bex", "stmary",
];
const NEWTX_FAMILIES: [&str; 2] = ["txexs", "txbexs"];
const CMSY_RADICAL_CODE: usize = 0x70;

pub(super) type TallShapes = Box<[Option<TallShape>; 256]>;

pub(super) fn tall_shapes(doc: &Document, dict: &lopdf::Dictionary) -> Option<TallShapes> {
    let font = font_name(doc, dict)?;
    let names = math_glyph_names(doc, dict, &font);
    let named = names.iter().any(Option::is_some);
    let extension = names.iter().flatten().any(|name| names_a_size(name))
        || EXTENSION_FAMILIES
            .iter()
            .any(|family| font.starts_with(family))
        || font.contains("mathextension");
    if !extension && !is_tex_symbol_font(doc, dict) {
        return None;
    }
    let is_newtx = NEWTX_FAMILIES.iter().any(|family| font.starts_with(family));
    let shape = |code: usize| {
        let name = match names[code].as_deref() {
            None if !named && extension => EXTENSION_NAMES.get(code).copied(),
            None if !named && code == CMSY_RADICAL_CODE => Some("radical"),
            name => name,
        };
        let name = name.filter(|name| extension || ROOTS_OF_SYMBOL_FONTS.contains(name))?;
        let piece = is_newtx.then(|| piece_of_newtx(name)).flatten();
        piece.or_else(|| tall_shape_of_name(name))
    };
    Some(Box::new(std::array::from_fn(shape)))
}

fn names_a_size(name: &str) -> bool {
    let is_sized = name == "radicallow"
        || numbered_size(name).is_some()
        || SIGN_SIZES
            .iter()
            .any(|(size, ..)| *size != "text" && name.ends_with(size));
    is_sized && tall_shape_of_name(name).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_name_of_a_tall_sign_tells_what_it_is() {
        let sign = |name| tall_shape_of_name(name).map(|shape| shape.sign);
        assert_eq!(sign("parenleftbig"), Some(TallSign::Delimiter('(')));
        assert_eq!(sign("radicalBigg"), Some(TallSign::Radical));
        assert_eq!(sign("radical"), Some(TallSign::Radical));
        assert_eq!(sign("radicallow"), Some(TallSign::Radical));
        assert_eq!(sign("angleleftbig2"), Some(TallSign::Delimiter('\u{27E8}')));
        assert_eq!(sign("summationtext"), Some(TallSign::Operator('\u{2211}')));
        assert_eq!(
            sign("bracerightmid"),
            Some(TallSign::Piece('}', PiecePart::Middle))
        );
        for (name, operator) in [
            ("uni222B.dsp", '\u{222B}'),
            ("summationdisplay.1", '\u{2211}'),
            ("dblcontintegtext", '\u{222F}'),
            ("bigsqcap", '\u{2A05}'),
        ] {
            assert_eq!(sign(name), Some(TallSign::Operator(operator)), "{name}");
        }
        for name in [
            "parenleft",
            "summation",
            "parenleftbig20",
            "hatwide",
            "x",
            "uni2211",
        ] {
            assert_eq!(sign(name), None, "{name}");
        }
    }

    #[test]
    fn the_larger_sizes_of_a_sign_reach_further_down() {
        let bottom = |name| tall_shape_of_name(name).unwrap().bottom;
        for sizes in [
            &[
                "parenleftbig",
                "parenleftBig",
                "parenleftbigg",
                "parenleftBigg",
            ][..],
            &["braceleftbig1", "braceleftbig2", "braceleftbig19"],
            &["integraltext", "integraldisplay"],
            &["productdisplay", "integraldisplay"],
            &["uni222C.up", "uni222C.updsp"],
            &["bigsqcap", "hugesqcap"],
            &[
                "largellbracket",
                "Largellbracket",
                "LARGEllbracket",
                "hugellbracket",
            ],
        ] {
            assert!(
                sizes.is_sorted_by(|a, b| bottom(a) > bottom(b)),
                "{sizes:?}"
            );
        }
    }

    #[test]
    fn an_extension_font_is_known_by_the_sizes_it_names() {
        for name in [
            "parenleftbig3",
            "summationdisplay",
            "bracketrightBigg",
            "radicallow",
        ] {
            assert!(names_a_size(name), "{name}");
        }
        for name in ["summationtext", "parenleft", "bigdisplay"] {
            assert!(!names_a_size(name), "{name}");
        }
    }
}
