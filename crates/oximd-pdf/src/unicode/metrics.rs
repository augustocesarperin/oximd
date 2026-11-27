use std::hash::{Hash, Hasher};

use rustc_hash::FxHasher;

use super::*;

pub(super) fn simple_widths(
    doc: &Document,
    dict: &lopdf::Dictionary,
) -> (FxHashMap<u32, f64>, f64) {
    let mut widths = FxHashMap::default();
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

pub(super) fn type3_width_scale(doc: &Document, dict: &lopdf::Dictionary) -> Option<f64> {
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

pub(super) fn standard_font_metrics(dict: &lopdf::Dictionary) -> Option<&'static StandardMetrics> {
    dict.get(b"BaseFont")
        .ok()
        .and_then(|o| o.as_name().ok())
        .and_then(|name| standard_metrics(&String::from_utf8_lossy(name)))
}

pub(super) fn fill_missing_simple_widths(
    dict: &lopdf::Dictionary,
    encoding: &[Option<char>; 256],
    widths: &mut FxHashMap<u32, f64>,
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

pub(super) fn composite_widths(
    doc: &Document,
    cid: &lopdf::Dictionary,
) -> (FxHashMap<u32, f64>, f64) {
    let mut widths = FxHashMap::default();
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
    }) || matches!(family, "cmmib" | "cmbsy")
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
        .and_then(|descriptor| descriptor.get(b"MaxWidth").ok())
        .and_then(as_f64)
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

pub(super) fn detect_style(doc: &Document, dict: &lopdf::Dictionary) -> FontStyle {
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
        style.picture = matches!(bare.as_str(), "lcircle10" | "lcirclew10");
        style.family = family_of(&bare);
    }

    if let Some(fd) = font_descriptor(doc, dict) {
        if let Some(flags) = fd.get(b"Flags").ok().and_then(as_i64) {
            let flags = flags as u32;
            style.monospace |= !style.math && flags & FLAG_FIXED_PITCH != 0;
            style.italic |= flags & FLAG_ITALIC != 0;
            style.bold |= flags & FLAG_FORCE_BOLD != 0;
        }
        if let Some(weight) = fd.get(b"FontWeight").ok().and_then(as_i64) {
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

pub(super) fn is_math_font_name(bare: &str) -> bool {
    const MATH_FAMILIES: [&str; 13] = [
        "cmmi", "cmsy", "cmex", "cmbsy", "msam", "msbm", "eufm", "eurm", "rsfs", "txmi", "txsy",
        "txex", "pxmi",
    ];
    MATH_FAMILIES.iter().any(|family| bare.starts_with(family)) || bare.contains("math")
}

pub(super) fn as_i64(obj: &Object) -> Option<i64> {
    match obj {
        Object::Integer(v) => Some(*v),
        Object::Real(v) => Some(*v as i64),
        _ => None,
    }
}

pub(super) fn as_f64(obj: &Object) -> Option<f64> {
    match obj {
        Object::Integer(v) => Some(*v as f64),
        Object::Real(v) => Some(*v),
        _ => None,
    }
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
