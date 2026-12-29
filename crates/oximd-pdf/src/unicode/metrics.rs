use std::hash::{Hash, Hasher};

use rustc_hash::FxHasher;

use super::*;

pub(super) fn simple_widths(
    doc: &Document,
    dict: &lopdf::Dictionary,
) -> (FxHashMap<u32, f64>, f64) {
    let mut widths = FxHashMap::default();
    let first = i64_at(doc, dict, b"FirstChar").unwrap_or(0).max(0) as u32;
    if let Some(arr) = array_at(doc, dict, b"Widths") {
        for (i, w) in arr.iter().enumerate() {
            let Some(code) = u32::try_from(i).ok().and_then(|i| first.checked_add(i)) else {
                break;
            };
            if let Some(v) = as_f64(resolve(doc, w)) {
                widths.insert(code, v);
            }
        }
    }
    let default = font_descriptor(doc, dict)
        .and_then(|fd| f64_at(doc, fd, b"MissingWidth"))
        .unwrap_or(0.0);
    (widths, default)
}

pub(super) fn type3_width_scale(doc: &Document, dict: &lopdf::Dictionary) -> Option<f64> {
    if name_at(doc, dict, b"Subtype") != Some(b"Type3") {
        return None;
    }
    let [scale, ..] = numbers_at::<6>(doc, dict, b"FontMatrix")?;
    (scale != 0.0).then_some(scale.abs() * 1000.0)
}

pub(super) fn standard_font_metrics(
    doc: &Document,
    dict: &lopdf::Dictionary,
) -> Option<&'static StandardMetrics> {
    standard_metrics(&String::from_utf8_lossy(name_at(doc, dict, b"BaseFont")?))
}

pub(super) fn fill_missing_simple_widths(
    doc: &Document,
    dict: &lopdf::Dictionary,
    encoding: &[Option<char>; 256],
    widths: &mut FxHashMap<u32, f64>,
    default_width: &mut f64,
) {
    let metrics = standard_font_metrics(doc, dict);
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

pub(super) fn composite_widths(
    doc: &Document,
    cid: &lopdf::Dictionary,
) -> (FxHashMap<u32, f64>, f64) {
    let mut widths = FxHashMap::default();
    let default = f64_at(doc, cid, b"DW").unwrap_or(1000.0);
    let entries = array_at(doc, cid, b"W").map_or(&[][..], Vec::as_slice);
    let mut entries = entries.iter().map(|entry| resolve(doc, entry));
    let mut ranged = 0;
    while let Some(entry) = entries.next() {
        let Some(first) = as_i64(entry) else {
            continue;
        };
        let first = first.clamp(0, MAX_CID.into()) as u32;
        match entries.next() {
            Some(Object::Array(list)) => {
                let list = list.iter().map(|width| as_f64(resolve(doc, width)));
                let codes = (first..=MAX_CID).zip(list);
                widths.extend(codes.filter_map(|(code, width)| Some((code, width?))));
            }
            Some(last) => {
                let last = as_i64(last).unwrap_or(first.into());
                let last = last.clamp(0, MAX_CID.into()) as u32;
                let width = entries.next().and_then(as_f64).unwrap_or(default);
                ranged += last.saturating_sub(first);
                if ranged > MAX_RANGED_WIDTHS {
                    break;
                }
                widths.extend((first..=last).map(|code| (code, width)));
            }
            None => break,
        }
    }
    (widths, default)
}

const MAX_CID: u32 = 0xFFFF;
const MAX_RANGED_WIDTHS: u32 = 1 << 20;

// FontDescriptor /Flags bits, ISO 32000-1 table 121
pub(super) const FLAG_FIXED_PITCH: u32 = 1 << 0;
pub(super) const FLAG_ITALIC: u32 = 1 << 6;
pub(super) const FLAG_FORCE_BOLD: u32 = 1 << 18;
pub(super) const BOLD_FONT_WEIGHT: i64 = 600;

pub(super) fn is_heavy_weight_name(bare: &str) -> bool {
    let style = bare.rsplit_once(['-', ',']).map_or("", |(_, style)| style);
    ["bold", "black", "heavy", "demi"]
        .iter()
        .any(|weight| bare.contains(weight))
        || style.starts_with("medi")
        || is_tex_bold_name(bare)
}

pub(super) fn is_tex_bold_name(bare: &str) -> bool {
    let family = bare.trim_end_matches(|ch: char| ch.is_ascii_digit());
    let bold_series = ["bx", "bi", "bl", "sx"];
    ["cm", "ec", "sf"].iter().any(|prefix| {
        family.strip_prefix(prefix).is_some_and(|series| {
            bold_series.iter().any(|code| series.starts_with(code))
                || series == "b"
                || series.starts_with("ssbx")
                || series.starts_with("ssdc")
        })
    }) || matches!(family, "cmmib" | "cmbsy" | "eufb" | "eurb" | "eusb")
        || family.contains("txb")
        || family.contains("pxb")
}

pub(super) const MIN_GLYPHS_FOR_PITCH_CHECK: usize = 12;

pub(super) fn declares_wider_glyphs(
    doc: &Document,
    dict: &lopdf::Dictionary,
    widths: &FxHashMap<u32, f64>,
) -> bool {
    let Some(pitch) = widths.values().copied().find(|&width| width > 0.0) else {
        return false;
    };
    font_descriptor(doc, dict)
        .and_then(|descriptor| f64_at(doc, descriptor, b"MaxWidth"))
        .is_some_and(|max| max >= pitch * WIDE_GLYPH_RATIO)
}

pub(super) const WIDE_GLYPH_RATIO: f64 = 1.8;

pub(super) fn has_uniform_widths(widths: &FxHashMap<u32, f64>) -> bool {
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

fn has_varied_widths(widths: &FxHashMap<u32, f64>) -> bool {
    let mut drawn: Vec<f64> = widths.values().copied().filter(|&w| w > 0.0).collect();
    drawn.sort_unstable_by(f64::total_cmp);
    let most_alike = drawn.chunk_by(|a, b| a == b).map(<[f64]>::len).max();
    drawn.len() >= MIN_GLYPHS_FOR_PITCH_CHECK && most_alike.unwrap_or(0) * 2 < drawn.len()
}

pub(super) fn detect_style(
    doc: &Document,
    dict: &lopdf::Dictionary,
    widths: &FxHashMap<u32, f64>,
) -> FontStyle {
    let mut style = FontStyle {
        draws_its_own_glyphs: name_at(doc, dict, b"Subtype") == Some(b"Type3"),
        ..FontStyle::default()
    };

    if let Some(name) = name_at(doc, dict, b"BaseFont") {
        let name = String::from_utf8_lossy(name);
        let bare = name
            .rsplit('+')
            .next()
            .unwrap_or(&name)
            .to_ascii_lowercase();
        let alphabet = MathAlphabet::of_font(&bare);
        if is_heavy_weight_name(&bare) && alphabet != Some(MathAlphabet::DoubleStruck) {
            style.bold = true;
        }
        if bare.contains("italic") || bare.contains("oblique") {
            style.italic = true;
        }
        if is_monospace_font_name(&bare) {
            style.monospace = true;
        }
        style.math = alphabet.is_some() || is_math_font_name(&bare);
        style.symbol = starts_with_any(&bare, &SYMBOL_FAMILIES);
        style.picture = is_picture_font_name(&bare);
        style.family = family_of(&bare);
    }

    style.slanted = style.italic;
    if let Some(fd) = font_descriptor(doc, dict) {
        style.slanted |= f64_at(doc, fd, b"ItalicAngle").is_some_and(|angle| angle != 0.0);
        if let Some(flags) = i64_at(doc, fd, b"Flags") {
            let flags = flags as u32;
            style.monospace |=
                !style.math && flags & FLAG_FIXED_PITCH != 0 && !has_varied_widths(widths);
            style.italic |= flags & FLAG_ITALIC != 0;
            style.bold |= flags & FLAG_FORCE_BOLD != 0;
        }
        if let Some(weight) = i64_at(doc, fd, b"FontWeight") {
            style.bold |= weight >= BOLD_FONT_WEIGHT;
        }
    }

    style
}

fn family_of(bare: &str) -> u64 {
    let family = bare.split(['-', ',']).next().unwrap_or(bare);
    let mut hasher = FxHasher::default();
    family.hash(&mut hasher);
    hasher.finish()
}

fn is_picture_font_name(name: &str) -> bool {
    [
        "line10", "linew10", "lcircle", "xyatip", "xybtip", "xydash", "xybsql", "xycirc", "xycmat",
        "xycmbt", "xyeuat", "xyeubt",
    ]
    .iter()
    .any(|prefix| name.starts_with(prefix))
}

pub(super) fn is_math_font_name(bare: &str) -> bool {
    const MATH_FAMILIES: [&str; 27] = [
        "cmmi", "cmsy", "cmex", "cmbsy", "msam", "msbm", "eufm", "eufb", "eurm", "eurb", "eusm",
        "eusb", "euex", "rsfs", "lmmi", "lmsy", "lmex", "lasy", "mt2", "mtmi", "mtsy", "mtex",
        "mnsymbol", "kp--m", "esint", "stmary", "yhcmex",
    ];
    const MATH_STEMS: [&str; 13] = [
        "txmi", "txsy", "txex", "txbmi", "txbsy", "txbex", "pxmi", "pxsy", "pxex", "pxbmi",
        "pxbsy", "pxbex", "math",
    ];
    let is_of_a_family = MATH_FAMILIES.iter().any(|family| bare.starts_with(family));
    is_of_a_family && !bare.starts_with("mtextra")
        || MATH_STEMS.iter().any(|stem| bare.contains(stem))
}

pub(super) const MONOSPACE_FAMILIES: [&str; 9] = [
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
